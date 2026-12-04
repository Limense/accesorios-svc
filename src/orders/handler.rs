//! Public side of orders: the cart page, its refreshable lines and the
//! checkout. The cart itself lives in the browser (`static/cart.js`).

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::ExtensionRejection;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};

use serde::Deserialize;

use super::cart::{self, CartError};
use super::customer::{self, CustomerError};
use super::model::{NewOrder, OrderError};
use super::{code, views};
use crate::auth::client_ip;
use crate::web::form::FormData;
use crate::web::{AppState, error_response};

/// Public order creation: at most this many per address in this window.
pub const MAX_ORDERS: u32 = 10;
pub const ORDER_WINDOW: Duration = Duration::from_secs(10 * 60);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/carrito", get(cart_page))
        .route("/carrito/lineas", get(cart_lines))
        .route("/pedido", post(place_order))
        .route("/pedido/{code}", get(order_placed))
}

#[derive(Debug, Deserialize)]
struct LinesQuery {
    i: Option<String>,
}

fn no_store<T: IntoResponse>(body: T) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], body).into_response()
}

async fn cart_page(State(state): State<AppState>) -> Response {
    render_cart(&state, StatusCode::OK, views::CheckoutForm::default()).await
}

/// Renders the cart page from `form.items` (what the browser sent), so the
/// page is correct even when it is shown again after a validation error.
async fn render_cart(state: &AppState, status: StatusCode, form: views::CheckoutForm) -> Response {
    let items = cart::parse(&form.items).unwrap_or_default();
    let (categories, lines) =
        match tokio::try_join!(state.repo.categories(), state.orders.cart_lines(items)) {
            Ok(pair) => pair,
            Err(e) => return db_failure(state, &e).await,
        };
    let v = state.view();
    (
        status,
        no_store(views::cart_page(&v, &categories, &form, &lines)),
    )
        .into_response()
}

/// `GET /carrito/lineas?i=12.1,15.2`: just the lines and total as HTML.
async fn cart_lines(State(state): State<AppState>, Query(q): Query<LinesQuery>) -> Response {
    let items = cart::parse(q.i.as_deref().unwrap_or("")).unwrap_or_default();
    match state.orders.cart_lines(items).await {
        Ok(lines) => {
            let v = state.view();
            no_store(views::cart_fragment(&v, &lines))
        }
        Err(e) => db_failure(&state, &e).await,
    }
}

async fn place_order(
    State(state): State<AppState>,
    peer: Result<ConnectInfo<SocketAddr>, ExtensionRejection>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let form = FormData::parse(&body);
    let raw_items = form.text("items").to_string();
    let mut back = views::CheckoutForm {
        name: form.text("name").chars().take(customer::NAME_MAX).collect(),
        phone: form.text("phone").chars().take(20).collect(),
        note: form.text("note").chars().take(customer::NOTE_MAX).collect(),
        items: raw_items.clone(),
        error: None,
    };
    let v_error = |key: &str| state.view().t(key).to_string();

    let ip = client_ip(&headers, peer.ok().map(|c| c.0));
    let now = Instant::now();
    if let Some(wait) = state.order_limiter.blocked_for(&ip, now) {
        back.error = Some(v_error("checkout.error.too_many"));
        let mut r = render_cart(&state, StatusCode::TOO_MANY_REQUESTS, back).await;
        if let Ok(value) = wait.to_string().parse() {
            r.headers_mut().insert(header::RETRY_AFTER, value);
        }
        return r;
    }

    let items = match cart::parse(&raw_items) {
        Ok(items) => items,
        Err(CartError::Empty) => {
            back.error = Some(v_error("checkout.error.empty"));
            return render_cart(&state, StatusCode::UNPROCESSABLE_ENTITY, back).await;
        }
        Err(_) => {
            back.error = Some(v_error("checkout.error.cart"));
            back.items = String::new();
            return render_cart(&state, StatusCode::UNPROCESSABLE_ENTITY, back).await;
        }
    };
    let customer = match customer::parse(&back.name, &back.phone, &back.note) {
        Ok(c) => c,
        Err(e @ (CustomerError::Name | CustomerError::Phone)) => {
            back.error = Some(v_error(e.key()));
            return render_cart(&state, StatusCode::UNPROCESSABLE_ENTITY, back).await;
        }
    };

    match state.orders.create(NewOrder { customer, items }).await {
        Ok(placed) => {
            state.order_limiter.record_failure(&ip, now);
            Redirect::to(&format!("/pedido/{}", placed.code)).into_response()
        }
        Err(OrderError::Unavailable | OrderError::Overflow) => {
            back.error = Some(v_error("checkout.error.unavailable"));
            render_cart(&state, StatusCode::UNPROCESSABLE_ENTITY, back).await
        }
        Err(OrderError::Db(e)) => db_failure(&state, &e).await,
    }
}

async fn order_placed(State(state): State<AppState>, Path(raw): Path<String>) -> Response {
    let code = raw.to_ascii_uppercase();
    if !code::looks_valid(&code) {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    }
    let order = match state.orders.by_code(code).await {
        Ok(Some(o)) => o,
        Ok(None) => return error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => return db_failure(&state, &e).await,
    };
    let categories = match state.repo.categories().await {
        Ok(c) => c,
        Err(e) => return db_failure(&state, &e).await,
    };
    let v = state.view();
    let link = views::whatsapp_link(
        &state.config.store.whatsapp,
        &views::whatsapp_text(&v, &order),
    );
    no_store(views::order_placed(&v, &categories, &order, &link))
}

async fn db_failure(state: &AppState, error: &tokio_rusqlite::Error) -> Response {
    tracing::error!("database error: {error}");
    error_response(state, StatusCode::INTERNAL_SERVER_ERROR).await
}

//! Admin handlers for orders: list, detail and the status changes
//! (confirm, mark paid, deliver, cancel).

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::Deserialize;

use super::admin_views::{Notice, order_detail, order_list};
use super::model::{CancelOutcome, ConfirmOutcome, DeliverOutcome, OrderFilter, PayOutcome};
use crate::auth::extract::{AdminPost, AdminUser};
use crate::web::admin_layout::no_store;
use crate::web::{AppState, error_response};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/pedidos", get(list))
        .route("/admin/pedidos/{id}", get(detail))
        .route("/admin/pedidos/{id}/confirmar", post(confirm))
        .route("/admin/pedidos/{id}/pagado", post(pay))
        .route("/admin/pedidos/{id}/entregar", post(deliver))
        .route("/admin/pedidos/{id}/anular", post(cancel))
}

#[derive(Debug, Deserialize)]
struct ListQuery {
    f: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DetailQuery {
    done: Option<String>,
}

fn parse_id(raw: &str) -> Option<i64> {
    raw.parse().ok().filter(|id| *id > 0)
}

async fn db_failure(state: &AppState, e: impl std::fmt::Display + Send) -> Response {
    tracing::error!("admin orders: {e}");
    error_response(state, StatusCode::INTERNAL_SERVER_ERROR).await
}

async fn list(
    State(state): State<AppState>,
    user: AdminUser,
    Query(q): Query<ListQuery>,
) -> Response {
    let filter = OrderFilter::parse(q.f.as_deref().unwrap_or(""));
    match state.orders.list(filter).await {
        Ok(rows) => no_store(order_list(&state.view(), &user, &rows, filter)),
        Err(e) => db_failure(&state, e).await,
    }
}

async fn render_detail(
    state: &AppState,
    user: &AdminUser,
    id: i64,
    status: StatusCode,
    notice: Option<Notice>,
) -> Response {
    match state.orders.get(id).await {
        Ok(Some(order)) => {
            let page = order_detail(&state.view(), user, &order, notice.as_ref());
            (status, no_store(page)).into_response()
        }
        Ok(None) => error_response(state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(state, e).await,
    }
}

async fn detail(
    State(state): State<AppState>,
    user: AdminUser,
    Path(raw_id): Path<String>,
    Query(q): Query<DetailQuery>,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    let notice = match q.done.as_deref() {
        Some("confirmed") => Some(Notice::Confirmed),
        Some("paid") => Some(Notice::Paid),
        Some("delivered") => Some(Notice::Delivered),
        Some("cancelled") => Some(Notice::Cancelled),
        Some("cancelled_stock") => Some(Notice::CancelledStockReturned),
        Some("cancelled_paid") => Some(Notice::CancelledPaid),
        _ => None,
    };
    render_detail(&state, &user, id, StatusCode::OK, notice).await
}

fn done(id: i64, what: &str) -> Response {
    Redirect::to(&format!("/admin/pedidos/{id}?done={what}")).into_response()
}

async fn confirm(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.orders.confirm(id).await {
        Ok(ConfirmOutcome::Confirmed) => done(id, "confirmed"),
        Ok(ConfirmOutcome::NotPending(status)) => {
            render_detail(
                &state,
                &post.user,
                id,
                StatusCode::OK,
                Some(Notice::NotPending(status)),
            )
            .await
        }
        Ok(ConfirmOutcome::OutOfStock {
            name,
            label,
            wanted,
            available,
        }) => {
            let notice = Notice::OutOfStock {
                name,
                label,
                wanted,
                available,
            };
            render_detail(&state, &post.user, id, StatusCode::CONFLICT, Some(notice)).await
        }
        Ok(ConfirmOutcome::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

async fn pay(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.orders.mark_paid(id, post.user.username.clone()).await {
        Ok(PayOutcome::Paid) => done(id, "paid"),
        Ok(PayOutcome::AlreadyPaid) => {
            render_detail(
                &state,
                &post.user,
                id,
                StatusCode::OK,
                Some(Notice::AlreadyPaid),
            )
            .await
        }
        Ok(PayOutcome::NotPayable(status)) => {
            render_detail(
                &state,
                &post.user,
                id,
                StatusCode::CONFLICT,
                Some(Notice::NotPayable(status)),
            )
            .await
        }
        Ok(PayOutcome::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

async fn deliver(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.orders.deliver(id).await {
        Ok(DeliverOutcome::Delivered) => done(id, "delivered"),
        Ok(DeliverOutcome::NotConfirmed(status)) => {
            render_detail(
                &state,
                &post.user,
                id,
                StatusCode::CONFLICT,
                Some(Notice::NotPending(status)),
            )
            .await
        }
        Ok(DeliverOutcome::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

async fn cancel(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.orders.cancel(id).await {
        Ok(CancelOutcome::Cancelled { was_paid: true, .. }) => done(id, "cancelled_paid"),
        Ok(CancelOutcome::Cancelled {
            stock_returned: true,
            ..
        }) => done(id, "cancelled_stock"),
        Ok(CancelOutcome::Cancelled { .. }) => done(id, "cancelled"),
        Ok(CancelOutcome::NotCancellable(status)) => {
            render_detail(
                &state,
                &post.user,
                id,
                StatusCode::OK,
                Some(Notice::NotPending(status)),
            )
            .await
        }
        Ok(CancelOutcome::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

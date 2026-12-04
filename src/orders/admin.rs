//! Admin handlers for orders: list, detail, confirm and cancel.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::Deserialize;

use super::admin_views::{Notice, order_detail, order_list};
use super::model::{CancelOutcome, ConfirmOutcome};
use crate::auth::extract::{AdminPost, AdminUser};
use crate::web::admin_layout::no_store;
use crate::web::{AppState, error_response};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/pedidos", get(list))
        .route("/admin/pedidos/{id}", get(detail))
        .route("/admin/pedidos/{id}/confirmar", post(confirm))
        .route("/admin/pedidos/{id}/anular", post(cancel))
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

async fn list(State(state): State<AppState>, user: AdminUser) -> Response {
    match state.orders.list().await {
        Ok(rows) => no_store(order_list(&state.view(), &user, &rows)),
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
        Some("cancelled") => Some(Notice::Cancelled),
        _ => None,
    };
    render_detail(&state, &user, id, StatusCode::OK, notice).await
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
        Ok(ConfirmOutcome::Confirmed) => {
            Redirect::to(&format!("/admin/pedidos/{id}?done=confirmed")).into_response()
        }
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

async fn cancel(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.orders.cancel(id).await {
        Ok(CancelOutcome::Cancelled) => {
            Redirect::to(&format!("/admin/pedidos/{id}?done=cancelled")).into_response()
        }
        Ok(CancelOutcome::NotPending(status)) => {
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

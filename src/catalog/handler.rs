//! HTTP layer for the catalog: parse the request, call the repository,
//! render a view. No SQL and no HTML strings here.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;

use super::{search, views};
use crate::web::{AppState, error_response};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/tienda", get(shop))
        .route("/producto/{slug}", get(product))
}

#[derive(Debug, Deserialize)]
struct ShopQuery {
    cat: Option<String>,
    q: Option<String>,
}

async fn home(State(state): State<AppState>) -> Response {
    let result = async {
        let categories = state.repo.categories().await?;
        let latest = state.repo.latest(4).await?;
        Ok::<_, tokio_rusqlite::Error>((categories, latest))
    }
    .await;
    match result {
        Ok((categories, latest)) => {
            let v = state.view();
            views::home(&v, &categories, &latest).into_response()
        }
        Err(e) => db_failure(&state, &e).await,
    }
}

async fn shop(State(state): State<AppState>, Query(params): Query<ShopQuery>) -> Response {
    let query: String = params
        .q
        .unwrap_or_default()
        .trim()
        .chars()
        .take(80)
        .collect();

    let categories = match state.repo.categories().await {
        Ok(c) => c,
        Err(e) => return db_failure(&state, &e).await,
    };
    // Ignore a category that does not exist instead of showing an empty page.
    let selected = params
        .cat
        .filter(|key| categories.iter().any(|c| &c.key == key));

    let products = match state.repo.list(selected.clone()).await {
        Ok(list) => list
            .into_iter()
            .filter(|p| search::matches(&p.name, &query))
            .collect::<Vec<_>>(),
        Err(e) => return db_failure(&state, &e).await,
    };

    let v = state.view();
    views::shop(&v, &categories, selected.as_deref(), &query, &products).into_response()
}

async fn product(State(state): State<AppState>, Path(slug): Path<String>) -> Response {
    let categories = match state.repo.categories().await {
        Ok(c) => c,
        Err(e) => return db_failure(&state, &e).await,
    };
    let detail = match state.repo.by_slug(slug).await {
        Ok(Some(d)) => d,
        Ok(None) => return error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => return db_failure(&state, &e).await,
    };
    let related = match state.repo.list(Some(detail.summary.category.clone())).await {
        Ok(list) => list
            .into_iter()
            .filter(|p| p.id != detail.summary.id)
            .take(4)
            .collect::<Vec<_>>(),
        Err(e) => return db_failure(&state, &e).await,
    };
    let v = state.view();
    views::product(&v, &categories, &detail, &related).into_response()
}

async fn db_failure(state: &AppState, error: &tokio_rusqlite::Error) -> Response {
    tracing::error!("database error: {error}");
    error_response(state, StatusCode::INTERNAL_SERVER_ERROR).await
}

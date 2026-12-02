//! Web plumbing: shared state, router, health check, static files, errors.

pub mod layout;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::Markup;
use rust_embed::RustEmbed;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::catalog::repository::CatalogRepository;
use crate::catalog::{handler as catalog_handler, views::category_links};
use crate::config::Config;
use crate::i18n::I18n;
use layout::{View, error_page};

/// Files in `static/` (CSS, fonts) are compiled into the binary.
#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

#[derive(Clone)]
pub struct AppState {
    pub repo: CatalogRepository,
    pub config: Arc<Config>,
    pub i18n: Arc<I18n>,
}

impl AppState {
    /// A view for the store's default language.
    pub fn view(&self) -> View<'_> {
        View {
            cfg: &self.config,
            tr: self.i18n.translator(&self.config.store.default_locale),
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .merge(catalog_handler::routes())
        .route("/static/{*path}", get(static_file))
        .nest_service("/uploads", ServeDir::new("uploads"))
        .fallback(not_found)
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("same-origin"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// `GET /health`: 200 when the app and its database answer, 503 otherwise.
async fn health(State(state): State<AppState>) -> Response {
    match state.repo.ping().await {
        Ok(()) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"status":"ok"}"#,
        )
            .into_response(),
        Err(e) => {
            tracing::error!("health check failed: {e}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CONTENT_TYPE, "application/json")],
                r#"{"status":"error"}"#,
            )
                .into_response()
        }
    }
}

async fn static_file(Path(path): Path<String>) -> Response {
    match Assets::get(&path) {
        Some(file) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            (
                [
                    (header::CONTENT_TYPE, mime.to_string()),
                    (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
                ],
                file.data.into_owned(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn not_found(State(state): State<AppState>) -> Response {
    error_response(&state, StatusCode::NOT_FOUND).await
}

/// Renders a translated error page with the given status code.
pub async fn error_response(state: &AppState, status: StatusCode) -> Response {
    let (title, text) = if status == StatusCode::NOT_FOUND {
        ("errors.not_found_title", "errors.not_found_text")
    } else {
        ("errors.server_title", "errors.server_text")
    };
    let v = state.view();
    // The menu lists the categories; if the database is down we still render
    // the page, just without them.
    let categories = state.repo.categories().await.unwrap_or_default();
    let links = category_links(&v, &categories);
    let page: Markup = error_page(&v, &links, title, text);
    (status, page).into_response()
}

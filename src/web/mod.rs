//! Web plumbing: shared state, router, health check, static files, errors.

pub mod admin_layout;
pub mod form;
pub mod layout;

use std::sync::Arc;
use std::time::Duration;

/// Ordinary requests never carry more than a small form.
const FORM_BODY_LIMIT: usize = 64 * 1024;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Path, RawQuery, State};
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use maud::Markup;
use rust_embed::RustEmbed;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::auth::Auth;
use crate::auth::handler as auth_handler;
use crate::auth::rate_limit::LoginLimiter;
use crate::auth::session::Keys;
use crate::catalog::repository::CatalogRepository;
use crate::catalog::{handler as catalog_handler, views::category_links};
use crate::config::Config;
use crate::i18n::I18n;
use crate::orders::repository::OrdersRepository;
use crate::products::photos::Paths;
use crate::products::repository::ProductsRepository;
use layout::{View, error_page};

/// Files in `static/` (CSS, fonts) are compiled into the binary.
#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

/// Short content hash of each embedded file, computed once.
static ASSET_HASHES: std::sync::LazyLock<std::collections::HashMap<String, String>> =
    std::sync::LazyLock::new(|| {
        use sha2::{Digest, Sha256};
        Assets::iter()
            .filter_map(|name| {
                let file = Assets::get(&name)?;
                let digest = Sha256::digest(&file.data);
                let short: String = digest.iter().take(4).map(|b| format!("{b:02x}")).collect();
                Some((name.to_string(), short))
            })
            .collect()
    });

/// URL of a file in `static/` that changes whenever its content changes
/// (`/static/app.css?v=1a2b3c4d`). Browsers can then cache it for a year and
/// still pick up a new build immediately: no more hard reloads.
pub fn asset_url(name: &str) -> String {
    match ASSET_HASHES.get(name) {
        Some(hash) => format!("/static/{name}?v={hash}"),
        None => format!("/static/{name}"),
    }
}

#[derive(Clone)]
pub struct AppState {
    pub repo: CatalogRepository,
    pub config: Arc<Config>,
    pub i18n: Arc<I18n>,
    pub auth: Auth,
    pub products: ProductsRepository,
    pub orders: OrdersRepository,
    /// Throttles public order creation per address.
    pub order_limiter: Arc<LoginLimiter>,
    pub paths: Arc<Paths>,
    /// One photo is processed at a time: decoding is memory hungry and the
    /// shop has a single owner, so queueing is better than exhausting RAM.
    pub photo_gate: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub fn new(conn: tokio_rusqlite::Connection, config: Config, keys: Keys) -> Self {
        Self::with_paths(conn, config, keys, Paths::from_env())
    }

    pub fn with_paths(
        conn: tokio_rusqlite::Connection,
        config: Config,
        keys: Keys,
        paths: Paths,
    ) -> Self {
        Self {
            repo: CatalogRepository::new(conn.clone()),
            config: Arc::new(config),
            i18n: Arc::new(I18n::load()),
            products: ProductsRepository::new(conn.clone()),
            orders: OrdersRepository::new(conn.clone()),
            order_limiter: Arc::new(LoginLimiter::with_limits(
                crate::orders::handler::MAX_ORDERS,
                crate::orders::handler::ORDER_WINDOW,
            )),
            auth: Auth::new(conn, keys),
            paths: Arc::new(paths),
            photo_gate: Arc::new(tokio::sync::Semaphore::new(1)),
        }
    }

    /// A view for the store's default language.
    pub fn view(&self) -> View<'_> {
        View {
            cfg: &self.config,
            tr: self.i18n.translator(&self.config.store.default_locale),
        }
    }
}

pub fn router(state: AppState) -> Router {
    // Photo names are random and never reused, so browsers may keep them forever.
    let uploads = Router::new()
        .fallback_service(ServeDir::new(&state.paths.uploads))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        ));
    // Everything except photo uploads: small bodies (forms are tiny) and a
    // short deadline, so a stalled client cannot hold a connection open.
    let ordinary = Router::new()
        .route("/health", get(health))
        .merge(catalog_handler::routes())
        .merge(auth_handler::routes())
        .merge(crate::products::handler::routes())
        .merge(crate::orders::handler::routes())
        .merge(crate::orders::admin::routes())
        .route("/static/{*path}", get(static_file))
        .nest("/uploads", uploads)
        .layer(DefaultBodyLimit::max(FORM_BODY_LIMIT))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ));
    Router::new()
        .merge(ordinary)
        .merge(crate::products::handler::photo_routes())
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

async fn static_file(Path(path): Path<String>, RawQuery(query): RawQuery) -> Response {
    match Assets::get(&path) {
        Some(file) => {
            let mime = mime_guess::from_path(&path).first_or_octet_stream();
            // A request carrying the right hash can be cached "forever": a new
            // build has a different hash, hence a different URL.
            let versioned = ASSET_HASHES
                .get(&path)
                .is_some_and(|h| query.as_deref() == Some(&format!("v={h}")));
            let cache = if versioned {
                "public, max-age=31536000, immutable"
            } else {
                "public, max-age=3600"
            };
            (
                [
                    (header::CONTENT_TYPE, mime.to_string()),
                    (header::CACHE_CONTROL, cache.to_string()),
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
    let (title, text) = match status {
        StatusCode::NOT_FOUND => ("errors.not_found_title", "errors.not_found_text"),
        StatusCode::FORBIDDEN => ("errors.forbidden_title", "errors.forbidden_text"),
        _ => ("errors.server_title", "errors.server_text"),
    };
    let v = state.view();
    // The menu lists the categories; if the database is down we still render
    // the page, just without them.
    let categories = state.repo.categories().await.unwrap_or_default();
    let links = category_links(&v, &categories);
    let page: Markup = error_page(&v, &links, title, text);
    (status, page).into_response()
}

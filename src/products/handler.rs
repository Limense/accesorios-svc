//! HTTP layer for the admin product screens.

use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use tower_http::timeout::TimeoutLayer;

use super::form::{self, EXTRA_SIZE_ROWS, FormError, NEW_SIZE_ROWS};
use super::model::AdminProduct;
use super::photos::{self, MAX_UPLOAD_BYTES, PhotoError};
use super::repository::ProductError;
use super::views::{FormState, Notice, SizeField, product_form, product_list};
use crate::auth::extract::{AdminPost, AdminUser};
use crate::web::admin_layout::no_store;
use crate::web::form::FormData;
use crate::web::{AppState, error_response};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/productos", get(list).post(create))
        .route("/admin/productos/nuevo", get(new_form))
        .route("/admin/productos/{id}", get(edit_form).post(update))
        .route("/admin/productos/{id}/visibilidad", post(visibility))
}

/// The upload route is separate because it needs a bigger body limit and a
/// longer timeout than everything else (a phone photo over a slow connection).
pub fn photo_routes() -> Router<AppState> {
    Router::new()
        .route("/admin/productos/{id}/foto", post(upload_photo))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(120),
        ))
}

#[derive(Debug, Deserialize)]
struct NoticeQuery {
    created: Option<String>,
    saved: Option<String>,
}

impl NoticeQuery {
    fn notice(&self) -> Option<Notice> {
        if self.created.is_some() {
            Some(Notice::Created)
        } else if self.saved.is_some() {
            Some(Notice::Saved)
        } else {
            None
        }
    }
}

const MAX_PHOTO_MB: u64 = MAX_UPLOAD_BYTES as u64 / (1024 * 1024);

/// Category keys come from the translation files (`category.*`), so adding a
/// category is a locale change, not a code change. `extra` keeps a product's
/// current category selectable even if it is no longer in the list.
fn categories(state: &AppState, extra: Option<&str>) -> Vec<(String, String)> {
    let locale = &state.config.store.default_locale;
    let v = state.view();
    let mut keys: Vec<String> = state
        .i18n
        .keys(locale)
        .into_iter()
        .filter_map(|k| k.strip_prefix("category."))
        .filter(|k| !k.contains('.'))
        .map(str::to_string)
        .collect();
    if let Some(extra) = extra.filter(|e| !e.is_empty() && !keys.iter().any(|k| k == e)) {
        keys.push(extra.to_string());
    }
    let mut named: Vec<(String, String)> = keys
        .into_iter()
        .map(|k| {
            let name = v.category_name(&k);
            (k, name)
        })
        .collect();
    named.sort_by(|a, b| a.1.cmp(&b.1));
    named
}

fn keys_of(categories: &[(String, String)]) -> Vec<String> {
    categories.iter().map(|(k, _)| k.clone()).collect()
}

/// Rebuilds the form from what was just submitted, so an error never costs the owner their typing.
fn state_from_submission(
    form: &FormData,
    product: Option<&AdminProduct>,
    error: String,
) -> FormState {
    let (prefix, rows) = if product.is_some() {
        ("new_", EXTRA_SIZE_ROWS)
    } else {
        ("size_", NEW_SIZE_ROWS)
    };
    let new_rows = (1..=rows)
        .map(|i| {
            (
                form.get(&format!("{prefix}label_{i}"))
                    .unwrap_or("")
                    .to_string(),
                form.get(&format!("{prefix}stock_{i}"))
                    .unwrap_or("")
                    .to_string(),
            )
        })
        .collect();
    let sizes = product
        .map(|p| {
            p.variants
                .iter()
                .map(|v| SizeField {
                    id: v.id,
                    label: v.label.clone(),
                    stock: form
                        .get(&format!("stock_{}", v.id))
                        .map_or_else(|| v.stock.to_string(), str::to_string),
                })
                .collect()
        })
        .unwrap_or_default();
    FormState {
        name: form.get("name").unwrap_or("").to_string(),
        category: form.get("category").unwrap_or("").to_string(),
        price: form.get("price").unwrap_or("").to_string(),
        single_stock: form.get("stock").unwrap_or("").to_string(),
        new_rows,
        sizes,
        error: Some(error),
    }
}

fn parse_id(raw: &str) -> Option<i64> {
    raw.parse().ok().filter(|id| *id > 0)
}

async fn db_failure(state: &AppState, e: impl std::fmt::Display + Send) -> Response {
    tracing::error!("admin products: {e}");
    error_response(state, StatusCode::INTERNAL_SERVER_ERROR).await
}

async fn list(State(state): State<AppState>, user: AdminUser) -> Response {
    match state.products.list().await {
        Ok(rows) => no_store(product_list(&state.view(), &user, &rows)),
        Err(e) => db_failure(&state, e).await,
    }
}

async fn new_form(State(state): State<AppState>, user: AdminUser) -> Response {
    let cats = categories(&state, None);
    no_store(product_form(
        &state.view(),
        &user,
        None,
        &FormState::blank(),
        &cats,
        None,
        MAX_PHOTO_MB,
    ))
}

async fn create(State(state): State<AppState>, post: AdminPost) -> Response {
    let AdminPost { user, form: data } = post;
    let cats = categories(&state, None);
    let v = state.view();
    let rejected = |status: StatusCode, err: FormError| {
        let s = state_from_submission(&data, None, v.t(err.key()).to_string());
        (
            status,
            no_store(product_form(&v, &user, None, &s, &cats, None, MAX_PHOTO_MB)),
        )
            .into_response()
    };

    let new = match form::parse_new(&data, &keys_of(&cats)) {
        Ok(new) => new,
        Err(e) => return rejected(StatusCode::UNPROCESSABLE_ENTITY, e),
    };
    match state.products.create(new).await {
        Ok((id, _slug)) => {
            Redirect::to(&format!("/admin/productos/{id}?created=1")).into_response()
        }
        Err(ProductError::DuplicateSize) => {
            rejected(StatusCode::UNPROCESSABLE_ENTITY, FormError::DuplicateSize)
        }
        Err(e) => db_failure(&state, e).await,
    }
}

async fn edit_form(
    State(state): State<AppState>,
    user: AdminUser,
    Path(raw_id): Path<String>,
    Query(q): Query<NoticeQuery>,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    match state.products.get(id).await {
        Ok(Some(p)) => {
            let cats = categories(&state, Some(&p.category));
            let s = FormState::from_product(&p);
            no_store(product_form(
                &state.view(),
                &user,
                Some(&p),
                &s,
                &cats,
                q.notice(),
                MAX_PHOTO_MB,
            ))
        }
        Ok(None) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

async fn update(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let AdminPost { user, form: data } = post;
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    let product = match state.products.get(id).await {
        Ok(Some(p)) => p,
        Ok(None) => return error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => return db_failure(&state, e).await,
    };
    let cats = categories(&state, Some(&product.category));
    let v = state.view();
    let rejected = |err: FormError| {
        let s = state_from_submission(&data, Some(&product), v.t(err.key()).to_string());
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            no_store(product_form(
                &v,
                &user,
                Some(&product),
                &s,
                &cats,
                None,
                MAX_PHOTO_MB,
            )),
        )
            .into_response()
    };

    let edit = match form::parse_edit(&data, &keys_of(&cats), &product.variants) {
        Ok(edit) => edit,
        Err(e) => return rejected(e),
    };
    match state.products.update(id, edit).await {
        Ok(()) => Redirect::to(&format!("/admin/productos/{id}?saved=1")).into_response(),
        Err(ProductError::DuplicateSize) => rejected(FormError::DuplicateSize),
        Err(ProductError::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

async fn visibility(
    State(state): State<AppState>,
    Path(raw_id): Path<String>,
    post: AdminPost,
) -> Response {
    let Some(id) = parse_id(&raw_id) else {
        return error_response(&state, StatusCode::NOT_FOUND).await;
    };
    let active = post.form.get("active") == Some("1");
    match state.products.set_active(id, active).await {
        Ok(()) => Redirect::to(&format!("/admin/productos/{id}?saved=1")).into_response(),
        Err(ProductError::NotFound) => error_response(&state, StatusCode::NOT_FOUND).await,
        Err(e) => db_failure(&state, e).await,
    }
}

/// `POST /admin/productos/{id}/foto`: the raw image bytes as the body, the
/// CSRF token in `X-CSRF-Token` (sent by `static/admin.js`). Answers JSON.
async fn upload_photo(
    State(state): State<AppState>,
    user: AdminUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let token = headers
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !user.accepts_csrf(&state.auth.keys, token) {
        return json(StatusCode::FORBIDDEN, "forbidden");
    }
    let Some(id) = parse_id(&id) else {
        return json(StatusCode::NOT_FOUND, "not_found");
    };
    match state.products.get(id).await {
        Ok(Some(_)) => {}
        Ok(None) => return json(StatusCode::NOT_FOUND, "not_found"),
        Err(e) => return db_failure(&state, e).await,
    }
    if body.is_empty() {
        return json(StatusCode::UNPROCESSABLE_ENTITY, "not_an_image");
    }

    // Decoding is CPU and memory heavy: one at a time, off the async threads.
    let Ok(_permit) = state.photo_gate.acquire().await else {
        return json(StatusCode::INTERNAL_SERVER_ERROR, "server");
    };
    let paths = state.paths.clone();
    let stored = tokio::task::spawn_blocking(move || {
        let processed = photos::process(&body)?;
        photos::store(&paths, &processed, &body)
    })
    .await;
    let name = match stored {
        Ok(Ok(name)) => name,
        Ok(Err(PhotoError::NotAnImage)) => {
            return json(StatusCode::UNPROCESSABLE_ENTITY, "not_an_image");
        }
        Ok(Err(PhotoError::TooLarge)) => {
            return json(StatusCode::UNPROCESSABLE_ENTITY, "too_large");
        }
        Ok(Err(e)) => {
            tracing::error!("photo upload: {e}");
            return json(StatusCode::INTERNAL_SERVER_ERROR, "server");
        }
        Err(e) => {
            tracing::error!("photo task: {e}");
            return json(StatusCode::INTERNAL_SERVER_ERROR, "server");
        }
    };

    match state.products.set_photo(id, &name).await {
        Ok(old) => {
            if let Some(old) = old {
                photos::remove(&state.paths.uploads, &old);
            }
            let thumb = photos::thumb_name(&name);
            (
                StatusCode::OK,
                [
                    (axum::http::header::CONTENT_TYPE, "application/json"),
                    (axum::http::header::CACHE_CONTROL, "no-store"),
                ],
                format!(r#"{{"ok":true,"thumb":"/uploads/{thumb}"}}"#),
            )
                .into_response()
        }
        Err(e) => {
            // The product vanished or the write failed: do not leave orphan files.
            photos::remove(&state.paths.uploads, &name);
            tracing::error!("photo upload: {e}");
            json(StatusCode::INTERNAL_SERVER_ERROR, "server")
        }
    }
}

/// Fixed-shape JSON error. `code` is a short constant, never user input.
fn json(status: StatusCode, code: &'static str) -> Response {
    (
        status,
        [
            (axum::http::header::CONTENT_TYPE, "application/json"),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        format!(r#"{{"ok":false,"error":"{code}"}}"#),
    )
        .into_response()
}

//! Login, logout and the `/admin` entry point.

use std::net::SocketAddr;
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::ExtensionRejection;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{AppendHeaders, IntoResponse, Redirect, Response};
use axum::routing::{get, post};

use super::extract::{AdminPost, AdminRejection, AdminUser};
use super::session::{LOGIN_COOKIE, SESSION_COOKIE, SESSION_SECONDS, random_token};
use super::{client_ip, cookies, now_unix, password, views};
use crate::web::admin_layout::no_store;
use crate::web::form::FormData;
use crate::web::{AppState, error_response};

/// Longer than this cannot be a real password; skip the costly hash.
const MAX_ATTEMPT_BYTES: usize = 256;
const LOGIN_COOKIE_SECONDS: u64 = 3600;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin", get(admin_root))
        .route("/admin/login", get(login_form).post(login_submit))
        .route("/admin/logout", post(logout))
}

async fn admin_root(user: Result<AdminUser, AdminRejection>) -> Redirect {
    match user {
        Ok(_) => Redirect::to("/admin/productos"),
        Err(_) => Redirect::to("/admin/login"),
    }
}

/// The login form's CSRF token is tied to a short-lived cookie, since there is
/// no session yet. Returns the cookie value and whether it was just created.
fn login_binding(headers: &HeaderMap) -> (String, bool) {
    match cookies::get(headers, LOGIN_COOKIE) {
        Some(value) if !value.is_empty() && value.len() <= 64 => (value, false),
        _ => (random_token(16).unwrap_or_default(), true),
    }
}

fn login_response(
    state: &AppState,
    headers: &HeaderMap,
    status: StatusCode,
    username: &str,
    error_key: Option<(&str, Vec<(&str, String)>)>,
) -> Response {
    let (binding, is_new) = login_binding(headers);
    let v = state.view();
    let error = error_key.map(|(key, args)| {
        let args: Vec<(&str, &str)> = args.iter().map(|(k, val)| (*k, val.as_str())).collect();
        v.tf(key, &args)
    });
    let page = views::login_page(
        &v,
        &state.auth.keys.csrf_token(&binding),
        username,
        error.as_deref(),
    );
    let mut response = (status, no_store(page)).into_response();
    if is_new {
        let cookie = cookies::set(
            LOGIN_COOKIE,
            &binding,
            LOGIN_COOKIE_SECONDS,
            cookies::is_https(headers),
        );
        if let Ok(value) = cookie.parse() {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

async fn login_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    user: Result<AdminUser, AdminRejection>,
) -> Response {
    if user.is_ok() {
        return Redirect::to("/admin/productos").into_response();
    }
    login_response(&state, &headers, StatusCode::OK, "", None)
}

async fn login_submit(
    State(state): State<AppState>,
    peer: Result<ConnectInfo<SocketAddr>, ExtensionRejection>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ip = client_ip(&headers, peer.ok().map(|ConnectInfo(addr)| addr));
    let form = FormData::parse(&body);
    let typed_name = form.text("username").to_lowercase();

    // 1. Too many recent failures from this address: refuse before any work.
    if let Some(seconds) = state.auth.limiter.blocked_for(&ip, Instant::now()) {
        let minutes = seconds.div_ceil(60).to_string();
        let mut response = login_response(
            &state,
            &headers,
            StatusCode::TOO_MANY_REQUESTS,
            &typed_name,
            Some(("admin.login.blocked", vec![("minutes", minutes)])),
        );
        if let Ok(value) = seconds.to_string().parse() {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        return response;
    }

    // 2. The CSRF token must match the login cookie we handed out.
    let binding = cookies::get(&headers, LOGIN_COOKIE).unwrap_or_default();
    if binding.is_empty()
        || !state
            .auth
            .keys
            .csrf_matches(&binding, form.get("csrf").unwrap_or(""))
    {
        return error_response(&state, StatusCode::FORBIDDEN).await;
    }

    // 3. Check the credentials. Unknown users still pay for a hash, so the
    //    answer takes the same time either way.
    let attempt = form.get("password").unwrap_or("").to_string();
    let lookup = state.auth.users.by_username(&typed_name).await;
    let user = match lookup {
        Ok(user) => user,
        Err(e) => {
            tracing::error!("login lookup failed: {e}");
            return error_response(&state, StatusCode::INTERNAL_SERVER_ERROR).await;
        }
    };
    let stored = user.as_ref().map(|u| u.password_hash.clone());
    let checked = tokio::task::spawn_blocking(move || {
        if attempt.len() > MAX_ATTEMPT_BYTES {
            return false;
        }
        match stored {
            Some(hash) => password::verify(&attempt, &hash),
            None => {
                password::verify_against_dummy(&attempt);
                false
            }
        }
    })
    .await
    .unwrap_or(false);

    let Some(user) = user.filter(|_| checked) else {
        state.auth.limiter.record_failure(&ip, Instant::now());
        return login_response(
            &state,
            &headers,
            StatusCode::UNAUTHORIZED,
            &typed_name,
            Some(("admin.login.invalid", vec![])),
        );
    };

    // 4. Success: start the session and forget the login cookie.
    state.auth.limiter.clear(&ip);
    let secure = cookies::is_https(&headers);
    let token = match state.auth.keys.issue_session(user.id, now_unix()) {
        Ok(token) => token,
        Err(e) => {
            tracing::error!("cannot create a session: {e}");
            return error_response(&state, StatusCode::INTERNAL_SERVER_ERROR).await;
        }
    };
    (
        AppendHeaders([
            (
                header::SET_COOKIE,
                cookies::set(SESSION_COOKIE, &token, SESSION_SECONDS, secure),
            ),
            (header::SET_COOKIE, cookies::expire(LOGIN_COOKIE, secure)),
        ]),
        Redirect::to("/admin/productos"),
    )
        .into_response()
}

async fn logout(headers: HeaderMap, post: AdminPost) -> Response {
    let _ = post;
    (
        AppendHeaders([(
            header::SET_COOKIE,
            cookies::expire(SESSION_COOKIE, cookies::is_https(&headers)),
        )]),
        Redirect::to("/admin/login"),
    )
        .into_response()
}

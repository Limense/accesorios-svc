//! Extractors that guard `/admin/*`.
//!
//! * `AdminUser`: the request carries a valid session of an existing user, or
//!   it is redirected to the login page.
//! * `AdminPost`: the same, plus the body is a form whose `csrf` field matches
//!   the session. Every state-changing admin handler takes this.

use axum::body::to_bytes;
use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};

use super::cookies;
use super::now_unix;
use super::session::{Keys, SESSION_COOKIE};
use crate::web::form::FormData;
use crate::web::{AppState, error_response};

/// Admin forms are tiny; anything bigger is refused.
const FORM_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct AdminUser {
    pub id: i64,
    pub username: String,
    /// Token to put in the hidden `csrf` field of every admin form.
    pub csrf: String,
    nonce: String,
}

impl AdminUser {
    /// True when `given` is the CSRF token of this session (constant-time).
    pub fn accepts_csrf(&self, keys: &Keys, given: &str) -> bool {
        keys.csrf_matches(&self.nonce, given)
    }
}

pub enum AdminRejection {
    SignedOut,
    Db,
}

impl IntoResponse for AdminRejection {
    fn into_response(self) -> Response {
        match self {
            Self::SignedOut => Redirect::to("/admin/login").into_response(),
            Self::Db => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

impl FromRequestParts<AppState> for AdminUser {
    type Rejection = AdminRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let cookie =
            cookies::get(&parts.headers, SESSION_COOKIE).ok_or(AdminRejection::SignedOut)?;
        let session = state
            .auth
            .keys
            .read_session(&cookie, now_unix())
            .ok_or(AdminRejection::SignedOut)?;
        // Check the user still exists: deleting an account ends its sessions.
        let user = state
            .auth
            .users
            .by_id(session.user_id)
            .await
            .map_err(|e| {
                tracing::error!("session lookup failed: {e}");
                AdminRejection::Db
            })?
            .ok_or(AdminRejection::SignedOut)?;
        Ok(Self {
            id: user.id,
            username: user.username,
            csrf: state.auth.keys.csrf_token(&session.nonce),
            nonce: session.nonce,
        })
    }
}

pub struct AdminPost {
    pub user: AdminUser,
    pub form: FormData,
}

impl FromRequest<AppState> for AdminPost {
    type Rejection = Response;

    async fn from_request(req: Request, state: &AppState) -> Result<Self, Self::Rejection> {
        let (mut parts, body) = req.into_parts();
        let user = AdminUser::from_request_parts(&mut parts, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let bytes = to_bytes(body, FORM_LIMIT)
            .await
            .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE.into_response())?;
        let form = FormData::parse(&bytes);
        if !user.accepts_csrf(&state.auth.keys, form.get("csrf").unwrap_or("")) {
            return Err(error_response(state, StatusCode::FORBIDDEN).await);
        }
        Ok(Self { user, form })
    }
}

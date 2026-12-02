//! Admin authentication: password hashing, users, sessions, CSRF and the
//! login rate limit.

pub mod cookies;
pub mod extract;
pub mod handler;
pub mod password;
pub mod rate_limit;
pub mod repository;
pub mod session;
pub mod views;

use repository::{UserError, UserRepository};

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error(transparent)]
    Rule(#[from] password::RuleError),
    #[error(transparent)]
    User(#[from] UserError),
    #[error("could not hash the password: {0}")]
    Hash(String),
    #[error("password hashing task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
}

/// Hashes on a blocking thread: Argon2 takes ~50 ms and 19 MiB on purpose,
/// and must not stall the async runtime.
async fn hash_blocking(password: &str) -> Result<String, AuthError> {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || password::hash(&password))
        .await?
        .map_err(|e| AuthError::Hash(e.to_string()))
}

/// Validates and creates an admin. Returns the normalized username.
pub async fn create_user(
    users: &UserRepository,
    username: &str,
    password: &str,
) -> Result<String, AuthError> {
    let username = password::normalize_username(username)?;
    password::check_new_password(&username, password)?;
    let hash = hash_blocking(password).await?;
    users.create(&username, &hash).await?;
    Ok(username)
}

/// Replaces the password of an existing admin (the "forgot my password" path:
/// done from the terminal by whoever runs the server).
pub async fn set_password(
    users: &UserRepository,
    username: &str,
    password: &str,
) -> Result<String, AuthError> {
    let username = password::normalize_username(username)?;
    password::check_new_password(&username, password)?;
    let hash = hash_blocking(password).await?;
    users.set_password(&username, &hash).await?;
    Ok(username)
}

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::HeaderMap;
use rate_limit::LoginLimiter;
use session::Keys;

/// Everything the login needs, cloned cheaply into every request.
#[derive(Clone)]
pub struct Auth {
    pub users: UserRepository,
    pub keys: Arc<Keys>,
    pub limiter: Arc<LoginLimiter>,
}

impl Auth {
    pub fn new(conn: tokio_rusqlite::Connection, keys: Keys) -> Self {
        Self {
            users: UserRepository::new(conn),
            keys: Arc::new(keys),
            limiter: Arc::new(LoginLimiter::new()),
        }
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Address used to throttle logins. Behind Caddy the app only sees
/// 127.0.0.1, so the real visitor is the LAST `X-Forwarded-For` entry (the one
/// Caddy itself appended; earlier ones can be forged by the visitor).
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| peer.map(|p| p.ip().to_string()))
        .unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn client_ip_uses_the_last_forwarded_entry() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("6.6.6.6, 203.0.113.9"),
        );
        assert_eq!(client_ip(&h, None), "203.0.113.9");
    }

    #[test]
    fn client_ip_falls_back_to_the_peer() {
        let peer: SocketAddr = "198.51.100.4:5555".parse().unwrap();
        assert_eq!(client_ip(&HeaderMap::new(), Some(peer)), "198.51.100.4");
        assert_eq!(client_ip(&HeaderMap::new(), None), "unknown");
    }
}

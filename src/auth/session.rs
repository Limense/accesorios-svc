//! Signed session cookies and CSRF tokens.
//!
//! Nothing is stored on the server: the cookie carries `user_id.expires.nonce`
//! plus an HMAC-SHA256 tag made with a secret only the server knows. Change one
//! character and the tag stops matching. The CSRF token is another HMAC of the
//! session's nonce, so a token from one session is useless in another.

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

pub const SESSION_COOKIE: &str = "store_session";
/// Cookie that binds the CSRF token of the login form (there is no session yet).
pub const LOGIN_COOKIE: &str = "store_login";
/// How long a login lasts. Not renewed: after a week the owner signs in again.
pub const SESSION_SECONDS: u64 = 7 * 24 * 3600;
const MIN_SECRET_BYTES: usize = 32;

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("SESSION_SECRET must have at least {MIN_SECRET_BYTES} characters")]
    TooShort,
    #[error("cannot read or write the session key file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the system could not provide random bytes: {0}")]
    Random(String),
}

#[derive(Clone)]
pub struct Keys {
    secret: Vec<u8>,
}

/// What a valid session cookie says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionData {
    pub user_id: i64,
    pub nonce: String,
}

pub fn random_token(bytes: usize) -> Result<String, KeyError> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| KeyError::Random(e.to_string()))?;
    Ok(B64.encode(buf))
}

impl Keys {
    pub fn from_secret(secret: &[u8]) -> Result<Self, KeyError> {
        if secret.len() < MIN_SECRET_BYTES {
            return Err(KeyError::TooShort);
        }
        Ok(Self {
            secret: secret.to_vec(),
        })
    }

    /// A throw-away key: sessions die when the process stops. For tests and
    /// the in-memory database.
    pub fn random() -> Result<Self, KeyError> {
        Self::from_secret(random_token(32)?.as_bytes())
    }

    /// Uses `SESSION_SECRET` when set; otherwise reads `path`, creating it with
    /// a random secret the first time (and keeping it private to the owner).
    pub fn load(env_secret: Option<&str>, path: &Path) -> Result<Self, KeyError> {
        if let Some(secret) = env_secret.filter(|s| !s.is_empty()) {
            return Self::from_secret(secret.as_bytes());
        }
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_secret(text.trim().as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let secret = random_token(32)?;
                write_private(path, &secret)?;
                Self::from_secret(secret.as_bytes())
            }
            Err(e) => Err(e.into()),
        }
    }

    fn mac(&self, label: &str, data: &str) -> HmacSha256 {
        let mut mac = <HmacSha256 as KeyInit>::new_from_slice(&self.secret)
            .expect("HMAC accepts keys of any length");
        mac.update(label.as_bytes());
        mac.update(b"|");
        mac.update(data.as_bytes());
        mac
    }

    fn tag(&self, label: &str, data: &str) -> String {
        B64.encode(self.mac(label, data).finalize().into_bytes())
    }

    fn tag_matches(&self, label: &str, data: &str, given: &str) -> bool {
        match B64.decode(given) {
            // `verify_slice` compares in constant time.
            Ok(bytes) => self.mac(label, data).verify_slice(&bytes).is_ok(),
            Err(_) => false,
        }
    }

    /// Builds the cookie value for a user who just signed in at unix time `now`.
    pub fn issue_session(&self, user_id: i64, now: u64) -> Result<String, KeyError> {
        let payload = format!("{user_id}.{}.{}", now + SESSION_SECONDS, random_token(16)?);
        Ok(format!("{payload}.{}", self.tag("session", &payload)))
    }

    /// `None` when the cookie is malformed, tampered with or expired.
    pub fn read_session(&self, cookie: &str, now: u64) -> Option<SessionData> {
        let (payload, tag) = cookie.rsplit_once('.')?;
        if !self.tag_matches("session", payload, tag) {
            return None;
        }
        let mut parts = payload.splitn(3, '.');
        let user_id: i64 = parts.next()?.parse().ok()?;
        let expires: u64 = parts.next()?.parse().ok()?;
        let nonce = parts.next()?.to_string();
        (expires > now).then_some(SessionData { user_id, nonce })
    }

    /// The CSRF token to put in a form for whoever holds `binding`
    /// (a session nonce, or the login cookie value before signing in).
    pub fn csrf_token(&self, binding: &str) -> String {
        self.tag("csrf", binding)
    }

    pub fn csrf_matches(&self, binding: &str, given: &str) -> bool {
        self.tag_matches("csrf", binding, given)
    }
}

#[cfg(unix)]
fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(content.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        Keys::from_secret(&[7u8; 32]).unwrap()
    }

    #[test]
    fn a_fresh_session_is_readable() {
        let k = keys();
        let cookie = k.issue_session(42, 1_000).unwrap();
        let data = k.read_session(&cookie, 1_001).unwrap();
        assert_eq!(data.user_id, 42);
        assert!(!data.nonce.is_empty());
    }

    #[test]
    fn expired_sessions_are_rejected() {
        let k = keys();
        let cookie = k.issue_session(1, 1_000).unwrap();
        assert!(
            k.read_session(&cookie, 1_000 + SESSION_SECONDS - 1)
                .is_some()
        );
        assert!(k.read_session(&cookie, 1_000 + SESSION_SECONDS).is_none());
    }

    #[test]
    fn tampering_breaks_the_signature() {
        let k = keys();
        let cookie = k.issue_session(1, 1_000).unwrap();
        // Try to become user 2 keeping the old tag.
        let forged = cookie.replacen("1.", "2.", 1);
        assert!(k.read_session(&forged, 1_001).is_none());
        // Flip the last character of the tag.
        let mut chars: Vec<char> = cookie.chars().collect();
        let last = chars.pop().unwrap();
        chars.push(if last == 'A' { 'B' } else { 'A' });
        assert!(
            k.read_session(&chars.into_iter().collect::<String>(), 1_001)
                .is_none()
        );
        assert!(k.read_session("", 1).is_none());
        assert!(k.read_session("garbage", 1).is_none());
        assert!(k.read_session("1.99999999999.abc.AAAA", 1).is_none());
    }

    #[test]
    fn another_secret_cannot_read_the_cookie() {
        let cookie = keys().issue_session(1, 1_000).unwrap();
        let other = Keys::from_secret(&[9u8; 32]).unwrap();
        assert!(other.read_session(&cookie, 1_001).is_none());
    }

    #[test]
    fn csrf_token_is_bound_to_its_session() {
        let k = keys();
        let token = k.csrf_token("nonce-a");
        assert!(k.csrf_matches("nonce-a", &token));
        assert!(!k.csrf_matches("nonce-b", &token));
        assert!(!k.csrf_matches("nonce-a", ""));
        assert!(!k.csrf_matches("nonce-a", "not base64 !!"));
    }

    #[test]
    fn session_and_csrf_tags_cannot_be_swapped() {
        // The label keeps a CSRF token from doubling as a session signature.
        let k = keys();
        assert_ne!(k.tag("session", "x"), k.tag("csrf", "x"));
    }

    #[test]
    fn short_secrets_are_refused() {
        assert!(matches!(
            Keys::from_secret(b"short"),
            Err(KeyError::TooShort)
        ));
    }

    #[test]
    fn key_file_is_created_once_and_reused() {
        let dir = std::env::temp_dir().join(format!("svc-key-{}", random_token(6).unwrap()));
        let path = dir.join("session.key");
        let first = Keys::load(None, &path).unwrap();
        let second = Keys::load(None, &path).unwrap();
        let cookie = first.issue_session(5, 10).unwrap();
        assert!(
            second.read_session(&cookie, 11).is_some(),
            "same key on reload"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn env_secret_wins_over_the_file() {
        let path = std::env::temp_dir().join("svc-should-not-exist/session.key");
        let k = Keys::load(Some(&"x".repeat(40)), &path).unwrap();
        assert!(k.read_session(&k.issue_session(1, 1).unwrap(), 2).is_some());
        assert!(!path.exists());
    }
}

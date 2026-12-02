//! Reading and writing cookies by hand (we only need two, both ASCII).

use axum::http::{HeaderMap, header};

/// Cookies are only sent under `/admin`, so shoppers' requests never carry them.
const COOKIE_PATH: &str = "/admin";

pub fn get(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

/// Caddy tells us the visitor came through HTTPS; then the cookie is `Secure`.
/// (Locally, over plain http, it must not be, or the browser would drop it.)
pub fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

pub fn set(name: &str, value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{name}={value}; Path={COOKIE_PATH}; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}")
}

pub fn expire(name: &str, secure: bool) -> String {
    set(name, "", 0, secure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn finds_a_cookie_among_several() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; store_session=abc.def; b=2"),
        );
        assert_eq!(get(&h, "store_session").as_deref(), Some("abc.def"));
        assert_eq!(get(&h, "nope"), None);
    }

    #[test]
    fn set_cookie_is_hardened() {
        let c = set("store_session", "v", 60, true);
        for part in [
            "HttpOnly",
            "SameSite=Lax",
            "Secure",
            "Path=/admin",
            "Max-Age=60",
        ] {
            assert!(c.contains(part), "{c} lacks {part}");
        }
        assert!(!set("n", "v", 60, false).contains("Secure"));
        assert!(expire("n", false).contains("Max-Age=0"));
    }
}

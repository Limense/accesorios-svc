//! Helpers shared by the integration tests that drive the real router.
#![allow(dead_code)] // each test file uses a different subset

use std::path::Path;

use accesorios_svc::auth::repository::UserRepository;
use accesorios_svc::auth::session::Keys;
use accesorios_svc::auth::{self, now_unix};
use accesorios_svc::catalog::import::import_file;
use accesorios_svc::config::Config;
use accesorios_svc::db;
use accesorios_svc::products::photos::Paths;
use accesorios_svc::web::{AppState, router};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode, header};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio_rusqlite::Connection;
use tower::ServiceExt;

pub const USERNAME: &str = "carla";
pub const PASSWORD: &str = "correct-password-1";

pub struct TestApp {
    pub app: Router,
    pub keys: Keys,
    pub conn: Connection,
    /// Private scratch folders for this test's uploads (removed on drop).
    pub paths: Paths,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        if let Some(root) = self.paths.uploads.parent() {
            std::fs::remove_dir_all(root).ok();
        }
    }
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: String,
}

impl Resp {
    pub fn location(&self) -> Option<&str> {
        self.headers
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
    }

    /// `(name, value)` of every `Set-Cookie`.
    pub fn set_cookies(&self) -> Vec<(String, String)> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|line| line.split(';').next()?.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    pub fn raw_set_cookie(&self, name: &str) -> Option<String> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|line| line.starts_with(&format!("{name}=")))
            .map(str::to_string)
    }

    pub fn cookie(&self, name: &str) -> Option<String> {
        self.set_cookies()
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }
}

/// A router over an in-memory database with the sample catalog and one admin.
pub async fn test_app() -> TestApp {
    let conn = db::open(":memory:").await.expect("database");
    import_file(&conn, Path::new("examples/catalog.sample.json"))
        .await
        .expect("import sample");
    auth::create_user(&UserRepository::new(conn.clone()), USERNAME, PASSWORD)
        .await
        .expect("create admin");
    let keys = Keys::random().unwrap();
    let config = Config::from_toml(include_str!("../../config/store.example.toml")).unwrap();
    let root = std::env::temp_dir().join(format!(
        "svc-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let paths = Paths {
        uploads: root.join("uploads"),
        originals: root.join("originals"),
    };
    let app = router(AppState::with_paths(
        conn.clone(),
        config,
        keys.clone(),
        paths.clone(),
    ));
    TestApp {
        app,
        keys,
        conn,
        paths,
    }
}

pub async fn send(app: &Router, req: Request<Body>) -> Resp {
    let response = app.clone().oneshot(req).await.expect("router answers");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), 4 << 20).await.unwrap();
    Resp {
        status,
        headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

pub fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().uri(uri);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}

pub fn encode(fields: &[(&str, &str)]) -> String {
    let mut s = form_urlencoded::Serializer::new(String::new());
    for (k, v) in fields {
        s.append_pair(k, v);
    }
    s.finish()
}

pub fn post(uri: &str, cookie: Option<&str>, fields: &[(&str, &str)]) -> Request<Body> {
    post_with(uri, cookie, fields, &[])
}

pub fn post_with(
    uri: &str,
    cookie: Option<&str>,
    fields: &[(&str, &str)],
    extra: &[(&str, &str)],
) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    for (k, v) in extra {
        b = b.header(*k, *v);
    }
    b.body(Body::from(encode(fields))).unwrap()
}

/// The value of the hidden `csrf` input in a rendered page.
pub fn csrf_in(html: &str) -> String {
    let marker = r#"name="csrf" value=""#;
    let start = html.find(marker).expect("page has a csrf field") + marker.len();
    html[start..start + html[start..].find('"').unwrap()].to_string()
}

pub struct SignedIn {
    /// Value for the `Cookie` request header.
    pub cookie: String,
    /// CSRF token valid for this session.
    pub csrf: String,
}

/// Signs in through the real login form and returns the session.
pub async fn sign_in(t: &TestApp) -> SignedIn {
    let form = send(&t.app, get("/admin/login", None)).await;
    let login_cookie = form.cookie("store_login").expect("login cookie");
    let csrf = csrf_in(&form.body);
    let cookie = format!("store_login={login_cookie}");
    let done = send(
        &t.app,
        post(
            "/admin/login",
            Some(&cookie),
            &[
                ("csrf", &csrf),
                ("username", USERNAME),
                ("password", PASSWORD),
            ],
        ),
    )
    .await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "login should redirect");
    let token = done.cookie("store_session").expect("session cookie");
    let session = t
        .keys
        .read_session(&token, now_unix())
        .expect("valid session");
    SignedIn {
        cookie: format!("store_session={token}"),
        csrf: t.keys.csrf_token(&session.nonce),
    }
}

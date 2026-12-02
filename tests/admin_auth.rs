//! Login, logout, sessions, CSRF and the login throttle, through the real router.

mod common;

use accesorios_svc::auth::now_unix;
use accesorios_svc::auth::session::SESSION_SECONDS;
use axum::http::StatusCode;
use common::*;

async fn login_attempt(t: &TestApp, username: &str, password: &str, ip: &str) -> Resp {
    let form = send(&t.app, get("/admin/login", None)).await;
    let cookie = format!("store_login={}", form.cookie("store_login").unwrap());
    send(
        &t.app,
        post_with(
            "/admin/login",
            Some(&cookie),
            &[
                ("csrf", &csrf_in(&form.body)),
                ("username", username),
                ("password", password),
            ],
            &[("x-forwarded-for", ip)],
        ),
    )
    .await
}

#[tokio::test]
async fn login_page_has_a_csrf_field_and_is_private() {
    let t = test_app().await;
    let r = send(&t.app, get("/admin/login", None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.contains(r#"name="csrf""#));
    assert!(r.body.contains("noindex"));
    assert_eq!(r.headers["cache-control"], "no-store");
    let cookie = r.raw_set_cookie("store_login").unwrap();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax"));
}

#[tokio::test]
async fn admin_without_a_session_goes_to_the_login() {
    let t = test_app().await;
    let r = send(&t.app, get("/admin", None)).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.location(), Some("/admin/login"));
}

#[tokio::test]
async fn correct_credentials_start_a_hardened_session() {
    let t = test_app().await;
    let form = send(&t.app, get("/admin/login", None)).await;
    let cookie = format!("store_login={}", form.cookie("store_login").unwrap());
    let r = send(
        &t.app,
        post_with(
            "/admin/login",
            Some(&cookie),
            &[
                ("csrf", &csrf_in(&form.body)),
                ("username", " CARLA "),
                ("password", PASSWORD),
            ],
            &[("x-forwarded-proto", "https")],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(r.location(), Some("/admin/productos"));
    let session = r.raw_set_cookie("store_session").unwrap();
    for flag in ["HttpOnly", "SameSite=Lax", "Secure", "Path=/admin"] {
        assert!(session.contains(flag), "{session} lacks {flag}");
    }
    let login_cookie = r.raw_set_cookie("store_login").unwrap();
    assert!(
        login_cookie.contains("Max-Age=0"),
        "login cookie is cleared"
    );
}

#[tokio::test]
async fn a_signed_in_visitor_is_recognised() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let r = send(&t.app, get("/admin", Some(&s.cookie))).await;
    assert_eq!(r.location(), Some("/admin/productos"));
    let login = send(&t.app, get("/admin/login", Some(&s.cookie))).await;
    assert_eq!(
        login.location(),
        Some("/admin/productos"),
        "no need to sign in twice"
    );
}

#[tokio::test]
async fn wrong_password_and_unknown_user_look_the_same() {
    let t = test_app().await;
    let wrong = login_attempt(&t, USERNAME, "not-the-password", "10.0.0.1").await;
    let unknown = login_attempt(&t, "nobody", "not-the-password", "10.0.0.2").await;
    for r in [&wrong, &unknown] {
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
        assert!(r.body.contains("Usuario o contraseña incorrectos."));
        assert!(r.cookie("store_session").is_none());
    }
}

#[tokio::test]
async fn login_without_a_valid_csrf_token_is_refused() {
    let t = test_app().await;
    let form = send(&t.app, get("/admin/login", None)).await;
    let cookie = format!("store_login={}", form.cookie("store_login").unwrap());
    let fields = |csrf: &'static str| {
        post(
            "/admin/login",
            Some(&cookie),
            &[
                ("csrf", csrf),
                ("username", USERNAME),
                ("password", PASSWORD),
            ],
        )
    };
    assert_eq!(
        send(&t.app, fields("forged")).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(send(&t.app, fields("")).await.status, StatusCode::FORBIDDEN);
    // And with no login cookie at all, even a "valid" token is useless.
    let no_cookie = post(
        "/admin/login",
        None,
        &[
            ("csrf", &csrf_in(&form.body)),
            ("username", USERNAME),
            ("password", PASSWORD),
        ],
    );
    assert_eq!(send(&t.app, no_cookie).await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn too_many_failures_block_that_address_only() {
    let t = test_app().await;
    for _ in 0..5 {
        let r = login_attempt(&t, USERNAME, "wrong-password", "203.0.113.7").await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    }
    // Even the right password is refused while blocked.
    let blocked = login_attempt(&t, USERNAME, PASSWORD, "203.0.113.7").await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers.contains_key("retry-after"));
    assert!(blocked.cookie("store_session").is_none());
    // Someone else is not affected.
    let other = login_attempt(&t, USERNAME, PASSWORD, "198.51.100.1").await;
    assert_eq!(other.status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn a_successful_login_resets_the_failure_count() {
    let t = test_app().await;
    for _ in 0..4 {
        login_attempt(&t, USERNAME, "wrong-password", "203.0.113.8").await;
    }
    assert_eq!(
        login_attempt(&t, USERNAME, PASSWORD, "203.0.113.8")
            .await
            .status,
        StatusCode::SEE_OTHER
    );
    for _ in 0..4 {
        let r = login_attempt(&t, USERNAME, "wrong-password", "203.0.113.8").await;
        assert_eq!(
            r.status,
            StatusCode::UNAUTHORIZED,
            "counter started again from zero"
        );
    }
}

#[tokio::test]
async fn tampered_or_expired_cookies_do_not_sign_you_in() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let forged = format!("{}x", s.cookie);
    assert_eq!(
        send(&t.app, get("/admin", Some(&forged))).await.location(),
        Some("/admin/login")
    );

    let expired = t
        .keys
        .issue_session(1, now_unix() - SESSION_SECONDS - 5)
        .unwrap();
    let cookie = format!("store_session={expired}");
    assert_eq!(
        send(&t.app, get("/admin", Some(&cookie))).await.location(),
        Some("/admin/login")
    );
}

#[tokio::test]
async fn deleting_the_user_ends_its_sessions() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    t.conn
        .call(|c| c.execute("DELETE FROM users", []))
        .await
        .unwrap();
    assert_eq!(
        send(&t.app, get("/admin", Some(&s.cookie)))
            .await
            .location(),
        Some("/admin/login")
    );
}

#[tokio::test]
async fn logout_needs_the_csrf_token_and_clears_the_cookie() {
    let t = test_app().await;
    let s = sign_in(&t).await;

    let forged = send(
        &t.app,
        post("/admin/logout", Some(&s.cookie), &[("csrf", "nope")]),
    )
    .await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);
    let signed_out_post = send(&t.app, post("/admin/logout", None, &[("csrf", &s.csrf)])).await;
    assert_eq!(signed_out_post.location(), Some("/admin/login"));

    let ok = send(
        &t.app,
        post("/admin/logout", Some(&s.cookie), &[("csrf", &s.csrf)]),
    )
    .await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER);
    assert!(
        ok.raw_set_cookie("store_session")
            .unwrap()
            .contains("Max-Age=0")
    );
}

#[tokio::test]
async fn a_csrf_token_from_another_session_is_rejected() {
    let t = test_app().await;
    let first = sign_in(&t).await;
    let second = sign_in(&t).await;
    assert_ne!(first.csrf, second.csrf);
    let r = send(
        &t.app,
        post(
            "/admin/logout",
            Some(&first.cookie),
            &[("csrf", &second.csrf)],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
}

//! Admin product screens against the real router and a real SQLite.

mod common;

use axum::http::StatusCode;
use common::*;

async fn product_id(t: &TestApp, slug: &'static str) -> i64 {
    t.conn
        .call(move |c| {
            c.query_row("SELECT id FROM products WHERE slug = ?1", [slug], |r| {
                r.get(0)
            })
        })
        .await
        .unwrap()
}

async fn scalar(t: &TestApp, sql: &'static str) -> i64 {
    t.conn
        .call(move |c| c.query_row(sql, [], |r| r.get(0)))
        .await
        .unwrap()
}

/// A signed POST: adds the session cookie and the CSRF token.
async fn signed_post(t: &TestApp, s: &SignedIn, uri: &str, fields: &[(&str, &str)]) -> Resp {
    let mut all = vec![("csrf", s.csrf.as_str())];
    all.extend_from_slice(fields);
    send(&t.app, post(uri, Some(&s.cookie), &all)).await
}

fn new_product<'a>(name: &'a str, price: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", name),
        ("category", "rings"),
        ("price", price),
        ("stock", "7"),
    ]
}

// ---------- access ----------

#[tokio::test]
async fn every_admin_product_url_requires_a_session() {
    let t = test_app().await;
    for uri in [
        "/admin/productos",
        "/admin/productos/nuevo",
        "/admin/productos/1",
    ] {
        let r = send(&t.app, get(uri, None)).await;
        assert_eq!(r.location(), Some("/admin/login"), "GET {uri}");
    }
    for uri in [
        "/admin/productos",
        "/admin/productos/1",
        "/admin/productos/1/visibilidad",
    ] {
        let r = send(&t.app, post(uri, None, &[("name", "x")])).await;
        assert_eq!(r.location(), Some("/admin/login"), "POST {uri}");
    }
    assert_eq!(
        scalar(&t, "SELECT COUNT(*) FROM products").await,
        5,
        "nothing was changed"
    );
}

#[tokio::test]
async fn posts_without_a_valid_csrf_token_change_nothing() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "anillo-flor").await;
    for (uri, fields) in [
        ("/admin/productos".to_string(), new_product("Intruso", "10")),
        (
            format!("/admin/productos/{id}"),
            new_product("Hackeado", "1"),
        ),
        (
            format!("/admin/productos/{id}/visibilidad"),
            vec![("active", "0")],
        ),
    ] {
        let mut all = vec![("csrf", "forged")];
        all.extend(fields);
        let r = send(&t.app, post(&uri, Some(&s.cookie), &all)).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{uri}");
    }
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM products").await, 5);
    assert_eq!(
        scalar(&t, "SELECT active FROM products WHERE slug='anillo-flor'").await,
        1
    );
    assert_eq!(
        scalar(
            &t,
            "SELECT price_cents FROM products WHERE slug='anillo-flor'"
        )
        .await,
        1600
    );
}

// ---------- list and form ----------

#[tokio::test]
async fn the_list_shows_every_product_and_never_gets_cached() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let r = send(&t.app, get("/admin/productos", Some(&s.cookie))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["cache-control"], "no-store");
    for name in [
        "Anillo flor",
        "Collar cruz",
        "Aros perla",
        "Pulsera de perlas",
    ] {
        assert!(r.body.contains(name), "{name}");
    }
    assert!(r.body.contains("S/ 16.00"));
    assert!(
        r.body.contains(r#"name="csrf""#),
        "the logout form carries a token"
    );
}

#[tokio::test]
async fn the_new_product_form_offers_the_categories_from_the_locale_files() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let r = send(&t.app, get("/admin/productos/nuevo", Some(&s.cookie))).await;
    assert_eq!(r.status, StatusCode::OK);
    for option in ["Aros", "Collares", "Pulseras", "Anillos"] {
        assert!(r.body.contains(&format!(">{option}</option>")), "{option}");
    }
    assert!(r.body.contains(r#"name="size_label_6""#), "six size rows");
}

// ---------- create ----------

#[tokio::test]
async fn creating_a_product_converts_the_price_to_cents_and_publishes_it() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let r = signed_post(
        &t,
        &s,
        "/admin/productos",
        &new_product("Aros nuevos", "13,50"),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    let id = product_id(&t, "aros-nuevos").await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/productos/{id}?created=1").as_str())
    );

    assert_eq!(
        scalar(
            &t,
            "SELECT price_cents FROM products WHERE slug='aros-nuevos'"
        )
        .await,
        1350
    );
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM variants WHERE product_id IN (SELECT id FROM products WHERE slug='aros-nuevos') AND label='' AND stock=7").await, 1);

    let shop = send(&t.app, get("/producto/aros-nuevos", None)).await;
    assert_eq!(shop.status, StatusCode::OK);
    assert!(shop.body.contains("S/ 13.50"));
}

#[tokio::test]
async fn creating_a_product_with_sizes_stores_each_size() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let mut fields = new_product("Anillo luna", "20");
    fields.extend([
        ("size_label_1", "8"),
        ("size_stock_1", "3"),
        ("size_label_2", "9"),
        ("size_stock_2", "4"),
    ]);
    let r = signed_post(&t, &s, "/admin/productos", &fields).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM variants v JOIN products p ON p.id=v.product_id WHERE p.slug='anillo-luna'").await, 2);
    assert_eq!(scalar(&t, "SELECT SUM(stock) FROM variants v JOIN products p ON p.id=v.product_id WHERE p.slug='anillo-luna'").await, 7);
    let page = send(&t.app, get("/producto/anillo-luna", None)).await;
    assert!(page.body.contains(">8<") && page.body.contains(">9<"));
}

#[tokio::test]
async fn two_products_with_the_same_name_get_different_slugs() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    signed_post(&t, &s, "/admin/productos", &new_product("Aros luna", "10")).await;
    signed_post(&t, &s, "/admin/productos", &new_product("Aros luna", "11")).await;
    assert_eq!(
        scalar(
            &t,
            "SELECT COUNT(*) FROM products WHERE slug IN ('aros-luna','aros-luna-2')"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn invalid_input_is_explained_keeps_what_was_typed_and_saves_nothing() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let before = scalar(&t, "SELECT COUNT(*) FROM products").await;
    let cases = [
        (new_product("Aros", "gratis"), "Escribe un precio válido"),
        (new_product("   ", "10"), "Escribe un nombre"),
        (
            vec![
                ("name", "Aros"),
                ("category", "sombreros"),
                ("price", "10"),
                ("stock", "1"),
            ],
            "Elige una categoría",
        ),
        (
            vec![
                ("name", "Aros"),
                ("category", "rings"),
                ("price", "10"),
                ("stock", "-4"),
            ],
            "El stock debe ser",
        ),
    ];
    for (fields, message) in cases {
        let r = signed_post(&t, &s, "/admin/productos", &fields).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{message}");
        assert!(r.body.contains(message), "{message}");
    }
    let r = signed_post(&t, &s, "/admin/productos", &new_product("Aros", "gratis")).await;
    assert!(
        r.body.contains(r#"value="Aros""#),
        "the typed name is still in the form"
    );
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM products").await, before);
}

#[tokio::test]
async fn product_names_are_escaped_in_the_admin_pages() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    signed_post(
        &t,
        &s,
        "/admin/productos",
        &new_product("<script>alert(1)</script>", "5"),
    )
    .await;
    let list = send(&t.app, get("/admin/productos", Some(&s.cookie))).await;
    assert!(list.body.contains("&lt;script&gt;"));
    assert!(!list.body.contains("<script>alert(1)"));
}

// ---------- edit ----------

#[tokio::test]
async fn editing_updates_price_stock_and_adds_a_size() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "anillo-flor").await;
    let page = send(
        &t.app,
        get(&format!("/admin/productos/{id}"), Some(&s.cookie)),
    )
    .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body.contains(r#"value="16.00""#),
        "price is shown in soles"
    );

    let variants: Vec<i64> = t
        .conn
        .call(move |c| {
            let mut st = c.prepare("SELECT id FROM variants WHERE product_id = ?1 ORDER BY id")?;
            st.query_map([id], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .await
        .unwrap();
    let (first, second) = (
        format!("stock_{}", variants[0]),
        format!("stock_{}", variants[1]),
    );
    let fields = [
        ("name", "Anillo flor dorado"),
        ("category", "rings"),
        ("price", "17,5"),
        (first.as_str(), "11"),
        (second.as_str(), "0"),
        ("new_label_1", "10"),
        ("new_stock_1", "6"),
    ];
    let r = signed_post(&t, &s, &format!("/admin/productos/{id}"), &fields).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/productos/{id}?saved=1").as_str())
    );

    assert_eq!(
        scalar(
            &t,
            "SELECT price_cents FROM products WHERE slug='anillo-flor'"
        )
        .await,
        1750
    );
    assert_eq!(
        scalar(
            &t,
            "SELECT name = 'Anillo flor dorado' FROM products WHERE slug='anillo-flor'"
        )
        .await,
        1
    );
    assert_eq!(scalar(&t, "SELECT SUM(stock) FROM variants v JOIN products p ON p.id=v.product_id WHERE p.slug='anillo-flor'").await, 17);
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM variants v JOIN products p ON p.id=v.product_id WHERE p.slug='anillo-flor'").await, 3);
    assert_eq!(scalar(&t, "SELECT slug = 'anillo-flor' FROM products WHERE id = (SELECT id FROM products WHERE name='Anillo flor dorado')").await, 1, "the URL does not change");

    let after = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(after.body.contains("Cambios guardados."));
}

#[tokio::test]
async fn a_failed_edit_rolls_back_everything() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "anillo-flor").await;
    // The ring already has size "8": adding it again must fail the whole edit.
    let fields = [
        ("name", "Nombre cambiado"),
        ("category", "rings"),
        ("price", "99"),
        ("new_label_1", "8"),
        ("new_stock_1", "1"),
    ];
    let r = signed_post(&t, &s, &format!("/admin/productos/{id}"), &fields).await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(r.body.contains("Hay tallas repetidas."));
    assert_eq!(
        scalar(
            &t,
            "SELECT price_cents FROM products WHERE slug='anillo-flor'"
        )
        .await,
        1600
    );
    assert_eq!(
        scalar(
            &t,
            "SELECT name = 'Anillo flor' FROM products WHERE slug='anillo-flor'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn one_product_cannot_change_the_stock_of_another() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = product_id(&t, "anillo-flor").await;
    let earring = product_id(&t, "aros-perla").await;
    let earring_variant: i64 = t
        .conn
        .call(move |c| {
            c.query_row(
                "SELECT id FROM variants WHERE product_id = ?1",
                [earring],
                |r| r.get(0),
            )
        })
        .await
        .unwrap();
    let key = format!("stock_{earring_variant}");
    let before = scalar(&t, "SELECT SUM(stock) FROM variants WHERE product_id = (SELECT id FROM products WHERE slug='aros-perla')").await;
    let fields = [
        ("name", "Anillo flor"),
        ("category", "rings"),
        ("price", "16"),
        (key.as_str(), "9999"),
    ];
    signed_post(&t, &s, &format!("/admin/productos/{ring}"), &fields).await;
    let after = scalar(&t, "SELECT SUM(stock) FROM variants WHERE product_id = (SELECT id FROM products WHERE slug='aros-perla')").await;
    assert_eq!(before, after);
}

#[tokio::test]
async fn unknown_products_are_a_404() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    for uri in [
        "/admin/productos/9999",
        "/admin/productos/abc",
        "/admin/productos/0",
        "/admin/productos/-3",
    ] {
        assert_eq!(
            send(&t.app, get(uri, Some(&s.cookie))).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
    let r = signed_post(&t, &s, "/admin/productos/9999", &new_product("X", "1")).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = signed_post(
        &t,
        &s,
        "/admin/productos/9999/visibilidad",
        &[("active", "0")],
    )
    .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

// ---------- visibility ----------

#[tokio::test]
async fn hiding_a_product_removes_it_from_the_shop_and_showing_brings_it_back() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let id = product_id(&t, "collar-cruz").await;
    let uri = format!("/admin/productos/{id}/visibilidad");

    let r = signed_post(&t, &s, &uri, &[("active", "0")]).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(
        send(&t.app, get("/producto/collar-cruz", None))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert!(
        !send(&t.app, get("/tienda", None))
            .await
            .body
            .contains("Collar cruz")
    );

    let admin = send(&t.app, get("/admin/productos", Some(&s.cookie))).await;
    assert!(
        admin.body.contains("Collar cruz") && admin.body.contains("Oculto"),
        "still listed for the owner"
    );
    let edit = send(
        &t.app,
        get(&format!("/admin/productos/{id}"), Some(&s.cookie)),
    )
    .await;
    assert!(edit.body.contains("Mostrar en la tienda"));

    signed_post(&t, &s, &uri, &[("active", "1")]).await;
    assert_eq!(
        send(&t.app, get("/producto/collar-cruz", None))
            .await
            .status,
        StatusCode::OK
    );
}

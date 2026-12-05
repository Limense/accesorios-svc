//! Integration tests: a real SQLite database (in memory) and the real router.

use std::path::Path;

use accesorios_svc::auth::session::Keys;
use accesorios_svc::catalog::import::{
    CatalogFile, ImportProduct, ImportVariant, apply, import_file,
};
use accesorios_svc::config::Config;
use accesorios_svc::db;
use accesorios_svc::web::{AppState, router};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tokio_rusqlite::Connection;
use tower::ServiceExt;

const SAMPLE: &str = "examples/catalog.sample.json";

async fn database() -> Connection {
    db::open(":memory:").await.expect("in-memory database")
}

async fn seeded() -> (Router, Connection) {
    let conn = database().await;
    import_file(&conn, Path::new(SAMPLE))
        .await
        .expect("import sample");
    let config = Config::from_toml(include_str!("../config/store.example.toml")).unwrap();
    let state = AppState::new(conn.clone(), config, Keys::random().unwrap());
    (router(state), conn)
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn count(conn: &Connection, table: &'static str) -> i64 {
    conn.call(move |c| c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)))
        .await
        .unwrap()
}

// ---------- import ----------

#[tokio::test]
async fn import_loads_the_sample_catalog() {
    let conn = database().await;
    let report = import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    assert_eq!(report.products_created, 5);
    assert_eq!(report.variants_added, 6); // the ring has two sizes
    assert_eq!(count(&conn, "products").await, 5);
}

#[tokio::test]
async fn running_the_import_twice_does_not_duplicate() {
    let conn = database().await;
    import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    let second = import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    assert_eq!(second.products_created, 0);
    assert_eq!(second.products_updated, 5);
    assert_eq!(second.variants_added, 0);
    assert_eq!(count(&conn, "products").await, 5);
    assert_eq!(count(&conn, "variants").await, 6);
}

#[tokio::test]
async fn reimport_never_overwrites_existing_stock() {
    let conn = database().await;
    import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    conn.call(|c| {
        c.execute(
            "UPDATE variants SET stock = 1 WHERE product_id = (SELECT id FROM products WHERE slug = 'aros-perla')",
            [],
        )
    })
    .await
    .unwrap();
    import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    let stock: i64 = conn
        .call(|c| {
            c.query_row(
                "SELECT v.stock FROM variants v JOIN products p ON p.id = v.product_id WHERE p.slug = 'aros-perla'",
                [],
                |r| r.get(0),
            )
        })
        .await
        .unwrap();
    assert_eq!(stock, 1, "stock sold in the shop must survive a re-import");
}

#[tokio::test]
async fn reimport_updates_price_and_keeps_stored_photo() {
    let conn = database().await;
    import_file(&conn, Path::new(SAMPLE)).await.unwrap();
    conn.call(|c| {
        c.execute(
            "UPDATE products SET photo = 'uploaded.jpg' WHERE slug = 'aros-perla'",
            [],
        )
    })
    .await
    .unwrap();
    let changed = std::fs::read_to_string(SAMPLE)
        .unwrap()
        .replace("\"price_cents\": 1000", "\"price_cents\": 1100");
    let file = accesorios_svc::catalog::import::parse(&changed).unwrap();
    apply(&conn, file).await.unwrap();
    let (price, photo): (i64, Option<String>) = conn
        .call(|c| {
            c.query_row(
                "SELECT price_cents, photo FROM products WHERE slug = 'aros-perla'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .await
        .unwrap();
    assert_eq!(price, 1100);
    assert_eq!(
        photo.as_deref(),
        Some("uploaded.jpg"),
        "null photo in file keeps the stored one"
    );
}

#[tokio::test]
async fn a_failing_import_changes_nothing() {
    let conn = database().await;
    // Built by hand to skip validation, so the database CHECK is what stops it.
    let file = CatalogFile {
        products: vec![
            ImportProduct {
                slug: "good".into(),
                category: "rings".into(),
                name: "Good".into(),
                price_cents: 100,
                photo: None,
                variants: vec![ImportVariant {
                    label: None,
                    stock: 1,
                }],
            },
            ImportProduct {
                slug: "bad".into(),
                category: "rings".into(),
                name: "Bad".into(),
                price_cents: 100,
                photo: None,
                variants: vec![ImportVariant {
                    label: None,
                    stock: -5,
                }],
            },
        ],
    };
    assert!(apply(&conn, file).await.is_err());
    assert_eq!(
        count(&conn, "products").await,
        0,
        "the transaction must roll back"
    );
}

// ---------- pages ----------

#[tokio::test]
async fn health_answers_ok() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"{"status":"ok"}"#);
}

#[tokio::test]
async fn home_shows_store_name_categories_and_products_from_locales() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Demo Store"));
    assert!(body.contains("Detalles que brillan contigo")); // hero.title from es.toml
    assert!(body.contains("Collares")); // category.necklaces
    assert!(body.contains("Collar cruz"));
    assert!(!body.contains("[missing text]"));
}

#[tokio::test]
async fn shop_filters_by_category() {
    let (app, _) = seeded().await;
    let (_, body) = get(&app, "/tienda?cat=rings").await;
    assert!(body.contains("Anillo flor"));
    assert!(!body.contains("Collar cruz"));
    assert!(body.contains("1 producto"));
}

#[tokio::test]
async fn search_ignores_accents_and_case() {
    let (app, _) = seeded().await;
    let (_, body) = get(&app, "/tienda?q=CORAZON").await;
    assert!(body.contains("Aros dorados corazón"));
    assert!(!body.contains("Aros perla"));
}

#[tokio::test]
async fn search_with_no_matches_shows_the_empty_message() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/tienda?q=zzzz").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("No encontramos productos con esa búsqueda."));
}

#[tokio::test]
async fn unknown_category_falls_back_to_the_whole_shop() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/tienda?cat=nope").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Collar cruz") && body.contains("Anillo flor"));
}

#[tokio::test]
async fn product_page_shows_sizes_and_stock_notes() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/producto/anillo-flor").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Talla"));
    assert!(body.contains(">8<") && body.contains(">9<"));
    assert!(body.contains("S/ 16.00"));

    let (_, sold_out) = get(&app, "/producto/pulsera-perlas").await;
    assert!(sold_out.contains("Producto agotado"));
}

#[tokio::test]
async fn missing_product_is_a_translated_404() {
    let (app, _) = seeded().await;
    let (status, body) = get(&app, "/producto/no-existe").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("No encontramos esa página"));
}

#[tokio::test]
async fn product_names_are_html_escaped() {
    let conn = database().await;
    let json = r#"{"products":[{"slug":"xss","category":"rings","name":"<script>alert(1)</script>",
        "price_cents":100,"variants":[{"stock":2}]}]}"#;
    apply(&conn, accesorios_svc::catalog::import::parse(json).unwrap())
        .await
        .unwrap();
    let config = Config::from_toml(include_str!("../config/store.example.toml")).unwrap();
    let app = router(AppState::new(conn, config, Keys::random().unwrap()));
    let (_, body) = get(&app, "/producto/xss").await;
    assert!(body.contains("&lt;script&gt;"));
    assert!(!body.contains("<script>alert(1)"));
}

#[tokio::test]
async fn static_css_is_served_with_the_right_type() {
    let (app, _) = seeded().await;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/static/app.css")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "text/css");
}

#[tokio::test]
async fn versioned_assets_are_cached_for_a_year_and_unversioned_ones_briefly() {
    let (app, _) = seeded().await;
    let (_, page) = get(&app, "/").await;
    let url = page
        .split('"')
        .find(|p| p.starts_with("/static/app.css?v="))
        .expect("the page links a versioned stylesheet")
        .to_string();
    let versioned = app
        .clone()
        .oneshot(Request::builder().uri(&url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(
        versioned.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    // A wrong or missing hash never gets the long cache.
    for uri in ["/static/app.css", "/static/app.css?v=deadbeef"] {
        let r = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            r.headers()[header::CACHE_CONTROL],
            "public, max-age=3600",
            "{uri}"
        );
    }
}

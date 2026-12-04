//! The shopper's side: add to cart, cart page, checkout and "order placed".

mod common;

use axum::http::StatusCode;
use common::*;

async fn variant_of(t: &TestApp, slug: &'static str, label: &'static str) -> i64 {
    t.conn
        .call(move |c| {
            c.query_row(
                "SELECT v.id FROM variants v JOIN products p ON p.id = v.product_id
                 WHERE p.slug = ?1 AND v.label = ?2",
                [slug, label],
                |r| r.get(0),
            )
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

fn checkout<'a>(items: &'a str, name: &'a str, phone: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("items", items),
        ("name", name),
        ("phone", phone),
        ("note", "talla 8, para regalo"),
    ]
}

// ---------- product page ----------

#[tokio::test]
async fn the_product_page_offers_sizes_and_an_add_button() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let page = send(&t.app, get("/producto/anillo-flor", None)).await;
    assert!(page.body.contains("data-add"));
    assert!(
        page.body
            .contains(&format!(r#"name="variant" value="{ring}""#))
    );
    assert!(page.body.contains("Agregar al carrito"));
}

#[tokio::test]
async fn a_product_without_sizes_carries_its_only_variant() {
    let t = test_app().await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let page = send(&t.app, get("/producto/aros-perla", None)).await;
    assert!(page.body.contains(&format!(
        r#"type="hidden" name="variant" value="{earrings}""#
    )));
}

#[tokio::test]
async fn a_sold_out_product_has_no_add_button() {
    let t = test_app().await;
    let page = send(&t.app, get("/producto/pulsera-perlas", None)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.body.contains("data-add"));
    assert!(page.body.contains("Producto agotado"));
}

#[tokio::test]
async fn every_public_page_links_the_cart_and_loads_the_script() {
    let t = test_app().await;
    for uri in ["/", "/tienda", "/producto/collar-cruz", "/carrito"] {
        let page = send(&t.app, get(uri, None)).await;
        assert!(page.body.contains(r#"href="/carrito""#), "{uri}");
        assert!(page.body.contains("/static/cart.js"), "{uri}");
    }
    let js = send(&t.app, get("/static/cart.js", None)).await;
    assert_eq!(js.status, StatusCode::OK);
    assert!(js.body.contains("localStorage"));
}

// ---------- cart page ----------

#[tokio::test]
async fn the_cart_lines_are_rendered_and_totaled_by_the_server() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let uri = format!("/carrito/lineas?i={ring}.2,{earrings}.3");
    let r = send(&t.app, get(&uri, None)).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["cache-control"], "no-store");
    assert!(r.body.contains("Anillo flor") && r.body.contains("Aros perla"));
    assert!(r.body.contains("S/ 62.00"), "2 × 16.00 + 3 × 10.00");
    assert!(
        r.body
            .contains(&format!(r#"data-valid="{ring},{earrings}""#))
    );
    assert!(!r.body.contains("Solo quedan"), "2 of 2 is fine");
}

#[tokio::test]
async fn the_cart_warns_when_the_quantity_exceeds_the_stock() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let r = send(&t.app, get(&format!("/carrito/lineas?i={ring}.5"), None)).await;
    assert!(r.body.contains("Solo quedan 2"));
}

#[tokio::test]
async fn unknown_hidden_or_garbage_items_never_break_the_cart() {
    let t = test_app().await;
    let hidden = variant_of(&t, "collar-cruz", "").await;
    t.conn
        .call(|c| {
            c.execute(
                "UPDATE products SET active = 0 WHERE slug = 'collar-cruz'",
                [],
            )
        })
        .await
        .unwrap();
    for q in [
        format!("{hidden}.1"),
        "999.1".into(),
        "x".into(),
        "".into(),
        "1.1;DROP TABLE orders".into(),
    ] {
        let r = send(
            &t.app,
            get(
                &format!("/carrito/lineas?i={}", q.replace(' ', "%20")),
                None,
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{q}");
        assert!(r.body.contains("Tu carrito está vacío"), "{q}");
    }
}

#[tokio::test]
async fn product_names_are_escaped_in_the_cart() {
    let t = test_app().await;
    t.conn
        .call(|c| c.execute("UPDATE products SET name = '<img src=x onerror=alert(1)>' WHERE slug = 'aros-perla'", []))
        .await
        .unwrap();
    let id = variant_of(&t, "aros-perla", "").await;
    let r = send(&t.app, get(&format!("/carrito/lineas?i={id}.1"), None)).await;
    assert!(r.body.contains("&lt;img"));
    assert!(!r.body.contains("<img src=x"));
}

#[tokio::test]
async fn the_cart_page_shows_the_checkout_form() {
    let t = test_app().await;
    let page = send(&t.app, get("/carrito", None)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(r#"action="/pedido""#));
    assert!(page.body.contains(r#"name="phone""#));
    assert!(
        page.body.contains("hidden"),
        "the form stays hidden while the cart is empty"
    );
}

// ---------- placing an order ----------

#[tokio::test]
async fn placing_an_order_creates_a_pending_order_with_server_prices() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let items = format!("{ring}.2,{earrings}.1");
    // The browser also "sends" prices and totals: they must be ignored.
    let mut fields = checkout(&items, "Lucía Pérez", "+51 987-654-321");
    fields.extend([
        ("price", "1"),
        ("total", "1"),
        ("total_cents", "1"),
        ("unit_price_cents", "1"),
    ]);
    let r = send(&t.app, post("/pedido", None, &fields)).await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    let location = r.location().unwrap().to_string();
    assert!(location.starts_with("/pedido/"), "{location}");

    assert_eq!(
        scalar(&t, "SELECT total_cents FROM orders").await,
        2 * 1600 + 1000
    );
    assert_eq!(
        scalar(&t, "SELECT COUNT(*) FROM orders WHERE status = 'pending'").await,
        1
    );
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM order_items").await, 2);
    assert_eq!(
        scalar(&t, "SELECT customer_phone = '51987654321' FROM orders").await,
        1
    );
    assert_eq!(
        scalar(&t, "SELECT SUM(stock) FROM variants").await,
        18, // 5+3+5+0+2+3 in the sample catalog
        "stock untouched"
    );
}

#[tokio::test]
async fn the_confirmation_page_shows_the_code_and_a_whatsapp_link() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let r = send(
        &t.app,
        post(
            "/pedido",
            None,
            &checkout(&format!("{ring}.1"), "Lucía Pérez", "987654321"),
        ),
    )
    .await;
    let location = r.location().unwrap().to_string();
    let code = location.trim_start_matches("/pedido/").to_string();

    let page = send(&t.app, get(&location, None)).await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.headers["cache-control"], "no-store");
    assert!(page.body.contains(&code));
    assert!(page.body.contains("Anillo flor"));
    assert!(page.body.contains("S/ 16.00"));
    assert!(page.body.contains("data-clear-cart"));
    assert!(page.body.contains(&format!(
        "https://wa.me/51900000000?text=Hola%2C%20quiero%20confirmar%20mi%20pedido%20{code}"
    )));
    assert!(
        !page.body.contains("987654321"),
        "the shopper's phone is not repeated on a public page"
    );
    assert!(!page.body.contains("Lucía Pérez"));

    let lower = send(
        &t.app,
        get(&format!("/pedido/{}", code.to_lowercase()), None),
    )
    .await;
    assert_eq!(lower.status, StatusCode::OK, "codes work in lowercase too");
}

#[tokio::test]
async fn unknown_or_malformed_codes_are_a_404() {
    let t = test_app().await;
    for code in ["ZZZZZZ", "abc", "A7K2Q0", "%27%20OR%201=1", "1"] {
        let r = send(&t.app, get(&format!("/pedido/{code}"), None)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{code}");
    }
}

#[tokio::test]
async fn mistakes_are_explained_keep_what_was_typed_and_create_nothing() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let items = format!("{ring}.1");
    let cases = [
        (checkout(&items, "", "987654321"), "Escribe tu nombre"),
        (checkout(&items, "A", "987654321"), "Escribe tu nombre"),
        (checkout(&items, "Lucía", "12345"), "celular válido"),
        (checkout(&items, "Lucía", "telefono"), "celular válido"),
        (checkout("", "Lucía", "987654321"), "carrito está vacío"),
        (
            checkout("999.1", "Lucía", "987654321"),
            "ya no está disponible",
        ),
        (
            checkout("abc", "Lucía", "987654321"),
            "problema con tu carrito",
        ),
    ];
    for (fields, message) in cases {
        let r = send(&t.app, post("/pedido", None, &fields)).await;
        assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY, "{message}");
        assert!(r.body.contains(message), "{message}");
    }
    let r = send(
        &t.app,
        post("/pedido", None, &checkout(&items, "Lucía", "12345")),
    )
    .await;
    assert!(r.body.contains(r#"value="Lucía""#), "name is kept");
    assert!(
        r.body.contains("Anillo flor"),
        "the cart is shown again from the posted items"
    );
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM orders").await, 0);
}

#[tokio::test]
async fn a_hidden_product_cannot_be_ordered() {
    let t = test_app().await;
    let id = variant_of(&t, "collar-cruz", "").await;
    t.conn
        .call(|c| {
            c.execute(
                "UPDATE products SET active = 0 WHERE slug = 'collar-cruz'",
                [],
            )
        })
        .await
        .unwrap();
    let r = send(
        &t.app,
        post(
            "/pedido",
            None,
            &checkout(&format!("{id}.1"), "Lucía", "987654321"),
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM orders").await, 0);
}

#[tokio::test]
async fn text_typed_by_shoppers_is_escaped_everywhere_it_appears() {
    let t = test_app().await;
    let id = variant_of(&t, "aros-perla", "").await;
    let items = format!("{id}.1");
    let mut fields = checkout(&items, "<b>Ana</b>", "987654321");
    fields[3] = ("note", "<script>alert(1)</script>");
    let r = send(&t.app, post("/pedido", None, &fields)).await;
    let code = r
        .location()
        .unwrap()
        .trim_start_matches("/pedido/")
        .to_string();
    let page = send(&t.app, get(&format!("/pedido/{code}"), None)).await;
    assert!(page.body.contains("&lt;script&gt;"));
    assert!(!page.body.contains("<script>alert"));
}

#[tokio::test]
async fn too_many_orders_from_one_address_are_throttled() {
    let t = test_app().await;
    let id = variant_of(&t, "aros-perla", "").await;
    let items = format!("{id}.1");
    let from = |ip: &'static str| [("x-forwarded-for", ip)];
    for n in 0..10 {
        let r = send(
            &t.app,
            post_with(
                "/pedido",
                None,
                &checkout(&items, "Lucía", "987654321"),
                &from("9.9.9.9"),
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::SEE_OTHER, "order {n}");
    }
    let blocked = send(
        &t.app,
        post_with(
            "/pedido",
            None,
            &checkout(&items, "Lucía", "987654321"),
            &from("9.9.9.9"),
        ),
    )
    .await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(blocked.headers.contains_key("retry-after"));
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM orders").await, 10);

    let other = send(
        &t.app,
        post_with(
            "/pedido",
            None,
            &checkout(&items, "Lucía", "987654321"),
            &from("8.8.8.8"),
        ),
    )
    .await;
    assert_eq!(
        other.status,
        StatusCode::SEE_OTHER,
        "another address is unaffected"
    );
}

//! Admin screens for orders, against the real router.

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

/// Places an order through the public form and returns its database id.
async fn place(t: &TestApp, items: &str) -> i64 {
    let r = send(
        &t.app,
        post(
            "/pedido",
            None,
            &[
                ("items", items),
                ("name", "Lucía Pérez"),
                ("phone", "987654321"),
                ("note", "talla 8"),
            ],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER, "{}", r.body);
    scalar(t, "SELECT MAX(id) FROM orders").await
}

async fn signed_post(t: &TestApp, s: &SignedIn, uri: &str) -> Resp {
    send(
        &t.app,
        post(uri, Some(&s.cookie), &[("csrf", s.csrf.as_str())]),
    )
    .await
}

// ---------- access ----------

#[tokio::test]
async fn every_order_url_requires_a_session() {
    let t = test_app().await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    for uri in ["/admin/pedidos".to_string(), format!("/admin/pedidos/{id}")] {
        assert_eq!(
            send(&t.app, get(&uri, None)).await.location(),
            Some("/admin/login"),
            "GET {uri}"
        );
    }
    for uri in [
        format!("/admin/pedidos/{id}/confirmar"),
        format!("/admin/pedidos/{id}/anular"),
    ] {
        let r = send(&t.app, post(&uri, None, &[])).await;
        assert_eq!(r.location(), Some("/admin/login"), "POST {uri}");
    }
    assert_eq!(
        scalar(&t, "SELECT COUNT(*) FROM orders WHERE status = 'pending'").await,
        1
    );
}

#[tokio::test]
async fn confirming_or_cancelling_needs_a_valid_csrf_token() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.2")).await;
    for action in ["confirmar", "anular"] {
        let r = send(
            &t.app,
            post(
                &format!("/admin/pedidos/{id}/{action}"),
                Some(&s.cookie),
                &[("csrf", "forged")],
            ),
        )
        .await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{action}");
    }
    assert_eq!(
        scalar(&t, "SELECT COUNT(*) FROM orders WHERE status = 'pending'").await,
        1
    );
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        2
    );
}

// ---------- list and detail ----------

#[tokio::test]
async fn the_list_shows_orders_with_their_status_and_never_gets_cached() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let empty = send(&t.app, get("/admin/pedidos", Some(&s.cookie))).await;
    assert!(empty.body.contains("Todavía no hay pedidos."));

    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.2")).await;
    let r = send(&t.app, get("/admin/pedidos", Some(&s.cookie))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["cache-control"], "no-store");
    assert!(
        r.body.contains("Lucía Pérez")
            && r.body.contains("Pendiente")
            && r.body.contains("S/ 32.00")
    );
    assert!(r.body.contains(&format!("/admin/pedidos/{id}")));
    assert!(r.body.contains("1 por confirmar"));
    assert!(r.body.contains(r#"href="/admin/pedidos""#), "nav link");
}

#[tokio::test]
async fn the_detail_shows_items_prices_and_a_contact_link_with_the_country_code() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let id = place(&t, &format!("{ring}.2,{earrings}.1")).await;
    let r = send(
        &t.app,
        get(&format!("/admin/pedidos/{id}"), Some(&s.cookie)),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.body.contains("Anillo flor") && r.body.contains("(8)") && r.body.contains("Aros perla")
    );
    assert!(r.body.contains("S/ 42.00"));
    assert!(r.body.contains("talla 8"));
    assert!(
        r.body.contains("https://wa.me/51987654321"),
        "9-digit numbers get the shop's country code"
    );
    assert!(r.body.contains("Confirmar pedido") && r.body.contains("Anular pedido"));
}

#[tokio::test]
async fn unknown_orders_are_a_404() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    for uri in [
        "/admin/pedidos/9999",
        "/admin/pedidos/abc",
        "/admin/pedidos/0",
        "/admin/pedidos/-1",
    ] {
        assert_eq!(
            send(&t.app, get(uri, Some(&s.cookie))).await.status,
            StatusCode::NOT_FOUND,
            "{uri}"
        );
    }
    assert_eq!(
        signed_post(&t, &s, "/admin/pedidos/9999/confirmar")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        signed_post(&t, &s, "/admin/pedidos/9999/anular")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

// ---------- confirming ----------

#[tokio::test]
async fn confirming_deducts_the_stock_once_even_if_clicked_twice() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let id = place(&t, &format!("{ring}.2,{earrings}.1")).await;
    let uri = format!("/admin/pedidos/{id}/confirmar");

    let first = signed_post(&t, &s, &uri).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert_eq!(
        first.location(),
        Some(format!("/admin/pedidos/{id}?done=confirmed").as_str())
    );
    assert_eq!(
        scalar(
            &t,
            "SELECT stock FROM variants WHERE id = (SELECT id FROM variants WHERE label = '8')"
        )
        .await,
        0
    );
    assert_eq!(scalar(&t, "SELECT stock FROM variants v JOIN products p ON p.id = v.product_id WHERE p.slug = 'aros-perla'").await, 2);

    let page = send(&t.app, get(first.location().unwrap(), Some(&s.cookie))).await;
    assert!(
        page.body
            .contains("Pedido confirmado. El stock ya se descontó.")
    );
    assert!(page.body.contains("Confirmado"));
    assert!(
        !page.body.contains("Confirmar pedido"),
        "no buttons once confirmed"
    );

    let again = signed_post(&t, &s, &uri).await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.body.contains("ya está confirmado; no se cambió nada"));
    assert_eq!(scalar(&t, "SELECT stock FROM variants v JOIN products p ON p.id = v.product_id WHERE p.slug = 'aros-perla'").await, 2, "not deducted twice");
}

#[tokio::test]
async fn without_enough_stock_the_owner_is_told_which_item_and_nothing_changes() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let earrings = variant_of(&t, "aros-perla", "").await; // 3 in stock
    let ring = variant_of(&t, "anillo-flor", "8").await; // 2 in stock
    let id = place(&t, &format!("{earrings}.1,{ring}.5")).await;

    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert!(r.body.contains("No hay stock suficiente de Anillo flor 8"));
    assert!(r.body.contains("pidieron 5 y hay 2"));
    assert_eq!(
        scalar(
            &t,
            "SELECT stock FROM variants WHERE id = (SELECT id FROM variants v WHERE v.label = '8')"
        )
        .await,
        2
    );
    assert_eq!(scalar(&t, "SELECT stock FROM variants v JOIN products p ON p.id = v.product_id WHERE p.slug = 'aros-perla'").await, 3, "the first line was not kept");
    assert_eq!(
        scalar(&t, "SELECT COUNT(*) FROM orders WHERE status = 'pending'").await,
        1
    );

    // The owner fixes the stock and tries again.
    t.conn
        .call(|c| c.execute("UPDATE variants SET stock = 5 WHERE label = '8'", []))
        .await
        .unwrap();
    let ok = signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER);
}

// ---------- cancelling ----------

#[tokio::test]
async fn cancelling_a_pending_order_changes_no_stock() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.2")).await;
    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/anular")).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/pedidos/{id}?done=cancelled").as_str())
    );
    assert_eq!(
        scalar(&t, "SELECT status = 'cancelled' FROM orders").await,
        1
    );
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        2
    );
    let page = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(page.body.contains("Pedido anulado.") && page.body.contains("Anulado"));

    let confirm = signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    assert!(confirm.body.contains("ya está anulado"));
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        2
    );
}

#[tokio::test]
async fn a_confirmed_order_cannot_be_cancelled_in_this_phase() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/anular")).await;
    assert!(r.body.contains("ya está confirmado; no se cambió nada"));
    assert_eq!(
        scalar(&t, "SELECT status = 'confirmed' FROM orders").await,
        1
    );
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        1
    );
}

#[tokio::test]
async fn customer_text_is_escaped_in_the_admin_pages() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let items = format!("{earrings}.1");
    send(
        &t.app,
        post(
            "/pedido",
            None,
            &[
                ("items", &items),
                ("name", "<script>x</script> Ana"),
                ("phone", "987654321"),
                ("note", "<img src=x onerror=1>"),
            ],
        ),
    )
    .await;
    let id = scalar(&t, "SELECT MAX(id) FROM orders").await;
    for uri in ["/admin/pedidos".to_string(), format!("/admin/pedidos/{id}")] {
        let r = send(&t.app, get(&uri, Some(&s.cookie))).await;
        assert!(r.body.contains("&lt;script&gt;"), "{uri}");
        assert!(
            !r.body.contains("<script>x") && !r.body.contains("<img src=x"),
            "{uri}"
        );
    }
}

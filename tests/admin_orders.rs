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
async fn cancelling_a_confirmed_order_returns_the_stock_once_even_if_clicked_twice() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.2")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        0
    );

    let uri = format!("/admin/pedidos/{id}/anular");
    let r = signed_post(&t, &s, &uri).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/pedidos/{id}?done=cancelled_stock").as_str())
    );
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        2
    );
    let page = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(page.body.contains("Pedido anulado. El stock se devolvió."));

    let again = signed_post(&t, &s, &uri).await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.body.contains("ya está anulado; no se cambió nada"));
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        2,
        "not returned twice"
    );
}

#[tokio::test]
async fn cancelling_a_paid_order_reminds_the_owner_to_refund() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/pagado")).await;
    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/anular")).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/pedidos/{id}?done=cancelled_paid").as_str())
    );
    let page = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(page.body.contains("devuelve el dinero por Yape"));
}

// ---------- paying and delivering ----------

#[tokio::test]
async fn marking_paid_records_the_total_and_shows_who_and_when_in_lima_time() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.2")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    t.conn
        .call(|c| c.execute("UPDATE orders SET created_at = '2026-12-04 07:33:10'", []))
        .await
        .unwrap();

    let uri = format!("/admin/pedidos/{id}/pagado");
    let r = signed_post(&t, &s, &uri).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/pedidos/{id}?done=paid").as_str())
    );
    assert_eq!(scalar(&t, "SELECT amount_cents FROM payments").await, 3200);

    let page = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(page.body.contains("Pago registrado."));
    assert!(page.body.contains("S/ 32.00 por Yape") && page.body.contains("registrado por carla"));
    assert!(
        page.body.contains("2026-12-04 02:33"),
        "UTC 07:33 is 02:33 in Lima"
    );
    assert!(!page.body.contains("2026-12-04 07:33"));
    assert!(
        !page.body.contains("Marcar como pagado"),
        "no second pay button"
    );

    let again = signed_post(&t, &s, &uri).await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.body.contains("ya tenía su pago registrado"));
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM payments").await, 1);
}

#[tokio::test]
async fn the_amount_comes_from_the_order_not_from_the_form() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    let r = send(
        &t.app,
        post(
            &format!("/admin/pedidos/{id}/pagado"),
            Some(&s.cookie),
            &[
                ("csrf", s.csrf.as_str()),
                ("amount", "1"),
                ("amount_cents", "1"),
                ("total", "1"),
            ],
        ),
    )
    .await;
    assert_eq!(r.status, StatusCode::SEE_OTHER);
    assert_eq!(scalar(&t, "SELECT amount_cents FROM payments").await, 1600);
}

#[tokio::test]
async fn a_pending_order_cannot_be_paid() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/pagado")).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert!(r.body.contains("el pedido está pendiente"));
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM payments").await, 0);
    let detail = send(
        &t.app,
        get(&format!("/admin/pedidos/{id}"), Some(&s.cookie)),
    )
    .await;
    assert!(
        !detail.body.contains("Marcar como pagado"),
        "the button is not even offered"
    );
}

#[tokio::test]
async fn delivering_a_confirmed_order_marks_it_and_keeps_stock() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;

    let early = signed_post(&t, &s, &format!("/admin/pedidos/{id}/entregar")).await;
    assert_eq!(
        early.status,
        StatusCode::CONFLICT,
        "a pending order cannot be delivered"
    );

    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    let r = signed_post(&t, &s, &format!("/admin/pedidos/{id}/entregar")).await;
    assert_eq!(
        r.location(),
        Some(format!("/admin/pedidos/{id}?done=delivered").as_str())
    );
    let page = send(&t.app, get(r.location().unwrap(), Some(&s.cookie))).await;
    assert!(page.body.contains("Pedido marcado como entregado."));
    assert!(page.body.contains("Entregado"));
    assert!(
        !page.body.contains("Anular pedido"),
        "a delivered order cannot be cancelled"
    );
    assert!(
        page.body.contains("Marcar como pagado"),
        "a delivered order may still be unpaid"
    );
    assert_eq!(
        scalar(&t, "SELECT stock FROM variants WHERE label = '8'").await,
        1
    );
}

// ---------- list filters ----------

#[tokio::test]
async fn the_list_can_be_filtered_and_shows_payment_status() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let earrings = variant_of(&t, "aros-perla", "").await;
    let unpaid = place(&t, &format!("{ring}.1")).await;
    let paid = place(&t, &format!("{earrings}.1")).await;
    for id in [unpaid, paid] {
        signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    }
    signed_post(&t, &s, &format!("/admin/pedidos/{paid}/pagado")).await;

    let all = send(&t.app, get("/admin/pedidos", Some(&s.cookie))).await;
    assert!(all.body.contains("Sin pagar") && all.body.contains("Pagado"));
    assert!(all.body.contains(r#"aria-current="page""#));

    let owed = send(&t.app, get("/admin/pedidos?f=unpaid", Some(&s.cookie))).await;
    assert!(owed.body.contains(&format!("/admin/pedidos/{unpaid}")));
    assert!(!owed.body.contains(&format!(r#"/admin/pedidos/{paid}""#)));

    let none = send(&t.app, get("/admin/pedidos?f=cancelled", Some(&s.cookie))).await;
    assert!(none.body.contains("No hay pedidos en esta vista."));

    let junk = send(
        &t.app,
        get("/admin/pedidos?f=1%20OR%201=1", Some(&s.cookie)),
    )
    .await;
    assert_eq!(
        junk.status,
        StatusCode::OK,
        "an unknown filter just shows everything"
    );
}

#[tokio::test]
async fn the_new_actions_need_a_session_and_a_csrf_token() {
    let t = test_app().await;
    let s = sign_in(&t).await;
    let ring = variant_of(&t, "anillo-flor", "8").await;
    let id = place(&t, &format!("{ring}.1")).await;
    signed_post(&t, &s, &format!("/admin/pedidos/{id}/confirmar")).await;
    for action in ["pagado", "entregar", "anular"] {
        let uri = format!("/admin/pedidos/{id}/{action}");
        assert_eq!(
            send(&t.app, post(&uri, None, &[])).await.location(),
            Some("/admin/login"),
            "{action}"
        );
        let forged = send(&t.app, post(&uri, Some(&s.cookie), &[("csrf", "forged")])).await;
        assert_eq!(forged.status, StatusCode::FORBIDDEN, "{action}");
    }
    assert_eq!(scalar(&t, "SELECT COUNT(*) FROM payments").await, 0);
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

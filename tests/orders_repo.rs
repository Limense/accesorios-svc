//! Business rules of orders, against a real SQLite database.

use accesorios_svc::db;
use accesorios_svc::orders::cart::CartItem;
use accesorios_svc::orders::customer;
use accesorios_svc::orders::model::{
    CancelOutcome, ConfirmOutcome, NewOrder, OrderError, OrderStatus,
};
use accesorios_svc::orders::repository::OrdersRepository;
use tokio_rusqlite::Connection;

struct Shop {
    conn: Connection,
    repo: OrdersRepository,
}

/// Products: ring (sizes 8 and 9, price 1600), pearl earrings (no size, price 1000).
async fn shop() -> Shop {
    let conn = db::open(":memory:").await.unwrap();
    conn.call(|c| {
        c.execute_batch(
            "INSERT INTO products (id, slug, category, name, price_cents) VALUES
               (1, 'anillo', 'rings', 'Anillo flor', 1600),
               (2, 'aros', 'earrings', 'Aros perla', 1000),
               (3, 'oculto', 'rings', 'Anillo oculto', 500);
             UPDATE products SET active = 0 WHERE id = 3;
             INSERT INTO variants (id, product_id, label, stock) VALUES
               (10, 1, '8', 2), (11, 1, '9', 3), (20, 2, '', 5), (30, 3, '', 4);",
        )
    })
    .await
    .unwrap();
    let repo = OrdersRepository::new(conn.clone());
    Shop { conn, repo }
}

fn item(variant_id: i64, qty: i64) -> CartItem {
    CartItem { variant_id, qty }
}

fn order(items: Vec<CartItem>) -> NewOrder {
    NewOrder {
        customer: customer::parse("Lucía Pérez", "987654321", "para regalo").unwrap(),
        items,
    }
}

async fn stock(s: &Shop, variant: i64) -> i64 {
    s.conn
        .call(move |c| {
            c.query_row("SELECT stock FROM variants WHERE id = ?1", [variant], |r| {
                r.get(0)
            })
        })
        .await
        .unwrap()
}

async fn count(s: &Shop, table: &'static str) -> i64 {
    s.conn
        .call(move |c| c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)))
        .await
        .unwrap()
}

// ---------- creating ----------

#[tokio::test]
async fn the_server_computes_the_total_from_database_prices() {
    let s = shop().await;
    let placed = s
        .repo
        .create(order(vec![item(10, 2), item(20, 3)]))
        .await
        .unwrap();
    assert_eq!(placed.total_cents, 2 * 1600 + 3 * 1000);
    let o = s.repo.get(placed.id).await.unwrap().unwrap();
    assert_eq!(o.total_cents, 6200);
    assert_eq!(o.status, OrderStatus::Pending);
    assert_eq!(o.lines.len(), 2);
    assert_eq!(o.lines[0].unit_price_cents, 1600);
    assert_eq!(o.lines[0].label, "8");
    assert_eq!(o.customer_phone, "987654321");
}

#[tokio::test]
async fn a_new_order_is_pending_and_does_not_touch_stock() {
    let s = shop().await;
    s.repo
        .create(order(vec![item(10, 2), item(11, 3), item(20, 5)]))
        .await
        .unwrap();
    assert_eq!(
        (
            stock(&s, 10).await,
            stock(&s, 11).await,
            stock(&s, 20).await
        ),
        (2, 3, 5)
    );
}

#[tokio::test]
async fn an_order_may_ask_for_more_than_the_stock_but_confirming_will_not() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(10, 9)])).await.unwrap();
    assert_eq!(placed.total_cents, 9 * 1600);
}

#[tokio::test]
async fn order_items_keep_the_price_at_the_time_of_sale() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(10, 1)])).await.unwrap();
    s.conn
        .call(|c| {
            c.execute(
                "UPDATE products SET price_cents = 9900, name = 'Renombrado' WHERE id = 1",
                [],
            )
        })
        .await
        .unwrap();
    let o = s.repo.get(placed.id).await.unwrap().unwrap();
    assert_eq!(o.lines[0].unit_price_cents, 1600);
    assert_eq!(o.lines[0].name, "Anillo flor");
    assert_eq!(o.total_cents, 1600);
}

#[tokio::test]
async fn unknown_or_hidden_items_reject_the_whole_order() {
    let s = shop().await;
    for bad in [vec![item(999, 1)], vec![item(10, 1), item(30, 1)]] {
        let err = s.repo.create(order(bad)).await.unwrap_err();
        assert!(matches!(err, OrderError::Unavailable));
    }
    assert_eq!(count(&s, "orders").await, 0);
    assert_eq!(count(&s, "order_items").await, 0, "nothing half-saved");
}

#[tokio::test]
async fn every_order_gets_its_own_code() {
    let s = shop().await;
    let a = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let b = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    assert_ne!(a.code, b.code);
    let found = s.repo.by_code(a.code.clone()).await.unwrap().unwrap();
    assert_eq!(found.id, a.id);
    assert!(s.repo.by_code("ZZZZZZ".into()).await.unwrap().is_none());
}

// ---------- confirming ----------

#[tokio::test]
async fn confirming_deducts_stock_exactly_once() {
    let s = shop().await;
    let placed = s
        .repo
        .create(order(vec![item(10, 2), item(20, 3)]))
        .await
        .unwrap();

    assert_eq!(
        s.repo.confirm(placed.id).await.unwrap(),
        ConfirmOutcome::Confirmed
    );
    assert_eq!((stock(&s, 10).await, stock(&s, 20).await), (0, 2));
    assert_eq!(
        s.repo.get(placed.id).await.unwrap().unwrap().status,
        OrderStatus::Confirmed
    );

    // A double click or a repeated request must not deduct again.
    assert_eq!(
        s.repo.confirm(placed.id).await.unwrap(),
        ConfirmOutcome::NotPending(OrderStatus::Confirmed)
    );
    assert_eq!((stock(&s, 10).await, stock(&s, 20).await), (0, 2));
}

#[tokio::test]
async fn without_enough_stock_nothing_changes() {
    let s = shop().await;
    // The first line is fine (2 of 5), the second is not (4 of 3).
    let placed = s
        .repo
        .create(order(vec![item(20, 2), item(11, 4)]))
        .await
        .unwrap();

    let outcome = s.repo.confirm(placed.id).await.unwrap();
    assert_eq!(
        outcome,
        ConfirmOutcome::OutOfStock {
            name: "Anillo flor".into(),
            label: "9".into(),
            wanted: 4,
            available: 3
        }
    );
    assert_eq!(
        (stock(&s, 20).await, stock(&s, 11).await),
        (5, 3),
        "the good line was rolled back too"
    );
    assert_eq!(
        s.repo.get(placed.id).await.unwrap().unwrap().status,
        OrderStatus::Pending
    );
}

#[tokio::test]
async fn two_orders_competing_for_the_last_units_only_one_wins() {
    let s = shop().await;
    let a = s.repo.create(order(vec![item(10, 2)])).await.unwrap();
    let b = s.repo.create(order(vec![item(10, 1)])).await.unwrap();
    assert_eq!(
        s.repo.confirm(a.id).await.unwrap(),
        ConfirmOutcome::Confirmed
    );
    assert!(matches!(
        s.repo.confirm(b.id).await.unwrap(),
        ConfirmOutcome::OutOfStock { available: 0, .. }
    ));
    assert_eq!(stock(&s, 10).await, 0);
}

#[tokio::test]
async fn simultaneous_confirmations_deduct_once() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 5)])).await.unwrap();
    let (a, b) = tokio::join!(s.repo.confirm(placed.id), s.repo.confirm(placed.id));
    let outcomes = [a.unwrap(), b.unwrap()];
    assert_eq!(
        outcomes
            .iter()
            .filter(|o| **o == ConfirmOutcome::Confirmed)
            .count(),
        1
    );
    assert_eq!(stock(&s, 20).await, 0, "5 - 5, not 5 - 10");
}

#[tokio::test]
async fn confirming_an_unknown_order_is_not_found() {
    let s = shop().await;
    assert_eq!(
        s.repo.confirm(12345).await.unwrap(),
        ConfirmOutcome::NotFound
    );
}

// ---------- cancelling ----------

#[tokio::test]
async fn cancelling_a_pending_order_leaves_stock_alone_and_blocks_confirming() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 2)])).await.unwrap();
    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::Cancelled
    );
    assert_eq!(stock(&s, 20).await, 5);
    assert_eq!(
        s.repo.confirm(placed.id).await.unwrap(),
        ConfirmOutcome::NotPending(OrderStatus::Cancelled)
    );
    assert_eq!(stock(&s, 20).await, 5);
}

#[tokio::test]
async fn a_confirmed_order_cannot_be_cancelled_yet() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 2)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::NotPending(OrderStatus::Confirmed)
    );
    assert_eq!(stock(&s, 20).await, 3);
    assert_eq!(s.repo.cancel(999).await.unwrap(), CancelOutcome::NotFound);
}

// ---------- listing ----------

#[tokio::test]
async fn the_list_shows_pending_first_oldest_first() {
    let s = shop().await;
    let first = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let second = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let third = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    s.conn
        .call(|c| {
            c.execute(
                "UPDATE orders SET created_at = '2026-01-01 10:00:00' WHERE id = 1",
                [],
            )?;
            c.execute(
                "UPDATE orders SET created_at = '2026-01-01 11:00:00' WHERE id = 2",
                [],
            )?;
            c.execute(
                "UPDATE orders SET created_at = '2026-01-01 12:00:00' WHERE id = 3",
                [],
            )
        })
        .await
        .unwrap();
    s.repo.confirm(second.id).await.unwrap();

    let rows = s.repo.list().await.unwrap();
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    assert_eq!(
        ids,
        vec![first.id, third.id, second.id],
        "pending (oldest first), then the rest"
    );
    assert_eq!(s.repo.pending_count().await.unwrap(), 2);
    assert_eq!(rows[0].item_count, 1);
}

// ---------- cart page data ----------

#[tokio::test]
async fn cart_lines_come_from_the_database_and_skip_unavailable_items() {
    let s = shop().await;
    let lines = s
        .repo
        .cart_lines(vec![item(10, 2), item(30, 1), item(999, 1), item(20, 1)])
        .await
        .unwrap();
    let ids: Vec<i64> = lines.iter().map(|l| l.variant_id).collect();
    assert_eq!(ids, vec![10, 20], "hidden and unknown variants are dropped");
    assert_eq!(lines[0].subtotal_cents(), 3200);
    assert_eq!(lines[0].stock, 2);
}

// ---------- schema ----------

#[tokio::test]
async fn the_database_itself_rejects_nonsense() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let bad = [
        "UPDATE orders SET status = 'shipped' WHERE id = 1",
        "UPDATE orders SET total_cents = -1 WHERE id = 1",
        "UPDATE order_items SET quantity = 0 WHERE order_id = 1",
        "INSERT INTO order_items (order_id, variant_id, product_name, unit_price_cents, quantity) VALUES (1, 20, 'x', 1, 1)",
    ];
    assert_eq!(placed.id, 1);
    for sql in bad {
        let r = s.conn.call(move |c| c.execute(sql, [])).await;
        assert!(r.is_err(), "{sql}");
    }
}

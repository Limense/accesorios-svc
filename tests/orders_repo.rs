//! Business rules of orders, against a real SQLite database.

use accesorios_svc::db;
use accesorios_svc::orders::cart::CartItem;
use accesorios_svc::orders::customer;
use accesorios_svc::orders::model::{
    CancelOutcome, ConfirmOutcome, DeliverOutcome, NewOrder, OrderError, OrderFilter, OrderStatus,
    PayOutcome,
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
        CancelOutcome::Cancelled {
            stock_returned: false,
            was_paid: false
        }
    );
    assert_eq!(stock(&s, 20).await, 5);
    assert_eq!(
        s.repo.confirm(placed.id).await.unwrap(),
        ConfirmOutcome::NotPending(OrderStatus::Cancelled)
    );
    assert_eq!(stock(&s, 20).await, 5);
}

#[tokio::test]
async fn cancelling_an_unknown_order_is_not_found() {
    let s = shop().await;
    assert_eq!(s.repo.cancel(999).await.unwrap(), CancelOutcome::NotFound);
}

#[tokio::test]
async fn cancelling_a_confirmed_order_returns_the_stock_exactly_once() {
    let s = shop().await;
    let placed = s
        .repo
        .create(order(vec![item(10, 2), item(20, 3)]))
        .await
        .unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    assert_eq!((stock(&s, 10).await, stock(&s, 20).await), (0, 2));

    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::Cancelled {
            stock_returned: true,
            was_paid: false
        }
    );
    assert_eq!(
        (stock(&s, 10).await, stock(&s, 20).await),
        (2, 5),
        "back to the start"
    );

    // A second cancel (double click, retry) must not give stock back again.
    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::NotCancellable(OrderStatus::Cancelled)
    );
    assert_eq!((stock(&s, 10).await, stock(&s, 20).await), (2, 5));
    assert_eq!(
        s.repo.get(placed.id).await.unwrap().unwrap().status,
        OrderStatus::Cancelled
    );
}

#[tokio::test]
async fn simultaneous_cancellations_return_stock_once() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 5)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    let (a, b) = tokio::join!(s.repo.cancel(placed.id), s.repo.cancel(placed.id));
    let ok = [a.unwrap(), b.unwrap()]
        .iter()
        .filter(|o| matches!(o, CancelOutcome::Cancelled { .. }))
        .count();
    assert_eq!(ok, 1);
    assert_eq!(stock(&s, 20).await, 5, "5 back, not 10");
}

#[tokio::test]
async fn a_cancelled_order_cannot_be_confirmed_again_to_take_stock_twice() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 2)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    s.repo.cancel(placed.id).await.unwrap();
    assert_eq!(
        s.repo.confirm(placed.id).await.unwrap(),
        ConfirmOutcome::NotPending(OrderStatus::Cancelled)
    );
    assert_eq!(stock(&s, 20).await, 5);
}

#[tokio::test]
async fn a_delivered_order_cannot_be_cancelled() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 2)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    s.repo.deliver(placed.id).await.unwrap();
    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::NotCancellable(OrderStatus::Delivered)
    );
    assert_eq!(
        stock(&s, 20).await,
        3,
        "the goods left the shop: stock stays down"
    );
}

#[tokio::test]
async fn cancelling_a_paid_order_reports_that_a_refund_is_due() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    s.repo.mark_paid(placed.id, "carla".into()).await.unwrap();
    assert_eq!(
        s.repo.cancel(placed.id).await.unwrap(),
        CancelOutcome::Cancelled {
            stock_returned: true,
            was_paid: true
        }
    );
    assert_eq!(
        count(&s, "payments").await,
        1,
        "the payment record is kept for the books"
    );
}

// ---------- paying ----------

#[tokio::test]
async fn marking_paid_records_the_full_total_once() {
    let s = shop().await;
    let placed = s
        .repo
        .create(order(vec![item(10, 2), item(20, 1)]))
        .await
        .unwrap();
    s.repo.confirm(placed.id).await.unwrap();

    assert_eq!(
        s.repo.mark_paid(placed.id, "carla".into()).await.unwrap(),
        PayOutcome::Paid
    );
    let o = s.repo.get(placed.id).await.unwrap().unwrap();
    let p = o.payment.expect("payment saved");
    assert_eq!(p.amount_cents, 2 * 1600 + 1000);
    assert_eq!(p.recorded_by, "carla");

    // Double click or retry: nothing is recorded twice.
    assert_eq!(
        s.repo.mark_paid(placed.id, "carla".into()).await.unwrap(),
        PayOutcome::AlreadyPaid
    );
    assert_eq!(count(&s, "payments").await, 1);
}

#[tokio::test]
async fn simultaneous_payments_record_one_row() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    let (a, b) = tokio::join!(
        s.repo.mark_paid(placed.id, "carla".into()),
        s.repo.mark_paid(placed.id, "carla".into())
    );
    let paid = [a.unwrap(), b.unwrap()]
        .iter()
        .filter(|o| **o == PayOutcome::Paid)
        .count();
    assert_eq!(paid, 1);
    assert_eq!(count(&s, "payments").await, 1);
}

#[tokio::test]
async fn the_amount_is_the_order_total_even_if_the_price_changes_later() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(10, 1)])).await.unwrap();
    s.repo.confirm(placed.id).await.unwrap();
    s.conn
        .call(|c| c.execute("UPDATE products SET price_cents = 9900 WHERE id = 1", []))
        .await
        .unwrap();
    s.repo.mark_paid(placed.id, "carla".into()).await.unwrap();
    assert_eq!(
        s.repo
            .get(placed.id)
            .await
            .unwrap()
            .unwrap()
            .payment
            .unwrap()
            .amount_cents,
        1600
    );
}

#[tokio::test]
async fn only_confirmed_or_delivered_orders_can_be_paid() {
    let s = shop().await;
    let pending = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    assert_eq!(
        s.repo.mark_paid(pending.id, "carla".into()).await.unwrap(),
        PayOutcome::NotPayable(OrderStatus::Pending)
    );
    let cancelled = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    s.repo.cancel(cancelled.id).await.unwrap();
    assert_eq!(
        s.repo
            .mark_paid(cancelled.id, "carla".into())
            .await
            .unwrap(),
        PayOutcome::NotPayable(OrderStatus::Cancelled)
    );
    assert_eq!(
        s.repo.mark_paid(999, "carla".into()).await.unwrap(),
        PayOutcome::NotFound
    );
    assert_eq!(count(&s, "payments").await, 0);

    let delivered = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    s.repo.confirm(delivered.id).await.unwrap();
    s.repo.deliver(delivered.id).await.unwrap();
    assert_eq!(
        s.repo
            .mark_paid(delivered.id, "carla".into())
            .await
            .unwrap(),
        PayOutcome::Paid,
        "pay on delivery"
    );
}

// ---------- delivering ----------

#[tokio::test]
async fn delivering_needs_a_confirmed_order_and_leaves_stock_alone() {
    let s = shop().await;
    let placed = s.repo.create(order(vec![item(20, 2)])).await.unwrap();
    assert_eq!(
        s.repo.deliver(placed.id).await.unwrap(),
        DeliverOutcome::NotConfirmed(OrderStatus::Pending)
    );
    s.repo.confirm(placed.id).await.unwrap();
    assert_eq!(
        s.repo.deliver(placed.id).await.unwrap(),
        DeliverOutcome::Delivered
    );
    let o = s.repo.get(placed.id).await.unwrap().unwrap();
    assert_eq!(o.status, OrderStatus::Delivered);
    assert!(o.delivered_at.is_some());
    assert_eq!(stock(&s, 20).await, 3, "delivering takes no stock");
    assert_eq!(
        s.repo.deliver(placed.id).await.unwrap(),
        DeliverOutcome::NotConfirmed(OrderStatus::Delivered)
    );
    assert_eq!(s.repo.deliver(999).await.unwrap(), DeliverOutcome::NotFound);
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

    let rows = s.repo.list(OrderFilter::All).await.unwrap();
    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    assert_eq!(
        ids,
        vec![first.id, third.id, second.id],
        "pending (oldest first), then the rest"
    );
    assert_eq!(s.repo.pending_count().await.unwrap(), 2);
    assert_eq!(rows[0].item_count, 1);
}

#[tokio::test]
async fn the_filters_pick_the_right_orders() {
    let s = shop().await;
    let pending = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let confirmed = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let paid = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let delivered_unpaid = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    let cancelled = s.repo.create(order(vec![item(20, 1)])).await.unwrap();
    for id in [confirmed.id, paid.id, delivered_unpaid.id] {
        s.repo.confirm(id).await.unwrap();
    }
    s.repo.mark_paid(paid.id, "carla".into()).await.unwrap();
    s.repo.deliver(delivered_unpaid.id).await.unwrap();
    s.repo.cancel(cancelled.id).await.unwrap();

    let ids = |f: OrderFilter| {
        let repo = s.repo.clone();
        async move {
            let mut v: Vec<i64> = repo.list(f).await.unwrap().iter().map(|r| r.id).collect();
            v.sort();
            v
        }
    };
    assert_eq!(ids(OrderFilter::All).await.len(), 5);
    assert_eq!(ids(OrderFilter::Pending).await, vec![pending.id]);
    assert_eq!(
        ids(OrderFilter::Confirmed).await,
        vec![confirmed.id, paid.id]
    );
    assert_eq!(
        ids(OrderFilter::Unpaid).await,
        vec![confirmed.id, delivered_unpaid.id]
    );
    assert_eq!(ids(OrderFilter::Delivered).await, vec![delivered_unpaid.id]);
    assert_eq!(ids(OrderFilter::Cancelled).await, vec![cancelled.id]);

    let rows = s.repo.list(OrderFilter::All).await.unwrap();
    assert!(rows.iter().find(|r| r.id == paid.id).unwrap().paid);
    assert!(!rows.iter().find(|r| r.id == confirmed.id).unwrap().paid);
}

#[test]
fn unknown_filter_values_fall_back_to_all() {
    assert_eq!(OrderFilter::parse("unpaid"), OrderFilter::Unpaid);
    for junk in ["", "x", "1 = 1; DROP TABLE orders", "UNPAID"] {
        assert_eq!(OrderFilter::parse(junk), OrderFilter::All, "{junk}");
    }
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
        "INSERT INTO payments (order_id, amount_cents, recorded_by) VALUES (1, -5, 'x')",
        "INSERT INTO payments (order_id, method, amount_cents, recorded_by) VALUES (1, 'bitcoin', 5, 'x')",
    ];
    assert_eq!(placed.id, 1);
    for sql in bad {
        let r = s.conn.call(move |c| c.execute(sql, [])).await;
        assert!(r.is_err(), "{sql}");
    }
    // One payment per order, enforced by the database itself.
    let first = "INSERT INTO payments (order_id, amount_cents, recorded_by) VALUES (1, 5, 'x')";
    assert!(s.conn.call(move |c| c.execute(first, [])).await.is_ok());
    assert!(s.conn.call(move |c| c.execute(first, [])).await.is_err());
}

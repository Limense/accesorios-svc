//! All SQL for orders. Stock is only ever touched by `confirm`.

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use tokio_rusqlite::Connection;

use super::cart::CartItem;
use super::code;
use super::model::{
    CancelOutcome, CartLine, ConfirmOutcome, NewOrder, Order, OrderError, OrderLine, OrderRow,
    OrderStatus, Placed,
};

#[derive(Clone)]
pub struct OrdersRepository {
    conn: Connection,
}

/// Most orders shown at once in the admin list.
const LIST_LIMIT: i64 = 200;

fn status_of(raw: String) -> OrderStatus {
    // The CHECK constraint guarantees a known value.
    OrderStatus::parse(&raw).unwrap_or(OrderStatus::Pending)
}

impl OrdersRepository {
    pub fn new(conn: Connection) -> Self {
        Self { conn }
    }

    /// Current data for the cart page. Unknown or hidden variants are left out.
    pub async fn cart_lines(
        &self,
        items: Vec<CartItem>,
    ) -> Result<Vec<CartLine>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let mut stmt = c.prepare(
                    "SELECT p.name, v.label, p.photo, p.price_cents, v.stock
                     FROM variants v JOIN products p ON p.id = v.product_id
                     WHERE v.id = ?1 AND p.active = 1",
                )?;
                let mut lines = Vec::new();
                for item in items {
                    let row = stmt
                        .query_row([item.variant_id], |r| {
                            Ok(CartLine {
                                variant_id: item.variant_id,
                                name: r.get(0)?,
                                label: r.get(1)?,
                                photo: r.get(2)?,
                                unit_price_cents: r.get(3)?,
                                qty: item.qty,
                                stock: r.get(4)?,
                            })
                        })
                        .optional()?;
                    lines.extend(row);
                }
                Ok(lines)
            })
            .await
    }

    /// Creates a pending order. Prices come from the database, never from the
    /// browser. Stock is NOT touched and NOT checked: it is validated when the
    /// owner confirms the order.
    pub async fn create(&self, new: NewOrder) -> Result<Placed, OrderError> {
        self.conn
            .call(move |c| -> Result<Result<Placed, OrderError>, rusqlite::Error> {
                let tx = c.transaction()?;
                let mut lines: Vec<(i64, String, String, i64, i64)> = Vec::new();
                let mut total: i64 = 0;
                for item in &new.items {
                    let row = tx
                        .query_row(
                            "SELECT p.name, v.label, p.price_cents
                             FROM variants v JOIN products p ON p.id = v.product_id
                             WHERE v.id = ?1 AND p.active = 1",
                            [item.variant_id],
                            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)),
                        )
                        .optional()?;
                    let Some((name, label, price)) = row else {
                        return Ok(Err(OrderError::Unavailable));
                    };
                    let Some(next) = price
                        .checked_mul(item.qty)
                        .and_then(|sub| total.checked_add(sub))
                    else {
                        return Ok(Err(OrderError::Overflow));
                    };
                    total = next;
                    lines.push((item.variant_id, name, label, price, item.qty));
                }

                // One connection serves every call in order, so checking and
                // inserting inside one transaction cannot race.
                let code = loop {
                    let candidate = code::generate();
                    let taken: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM orders WHERE code = ?1)",
                        [&candidate],
                        |r| r.get(0),
                    )?;
                    if !taken {
                        break candidate;
                    }
                };
                tx.execute(
                    "INSERT INTO orders (code, customer_name, customer_phone, note, total_cents)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![code, new.customer.name, new.customer.phone, new.customer.note, total],
                )?;
                let id = tx.last_insert_rowid();
                for (variant_id, name, label, price, qty) in &lines {
                    tx.execute(
                        "INSERT INTO order_items
                         (order_id, variant_id, product_name, variant_label, unit_price_cents, quantity)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![id, variant_id, name, label, price, qty],
                    )?;
                }
                tx.commit()?;
                Ok(Ok(Placed { id, code, total_cents: total }))
            })
            .await?
    }

    pub async fn by_code(&self, code: String) -> Result<Option<Order>, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let id: Option<i64> = c
                    .query_row("SELECT id FROM orders WHERE code = ?1", [&code], |r| {
                        r.get(0)
                    })
                    .optional()?;
                match id {
                    Some(id) => load(c, id),
                    None => Ok(None),
                }
            })
            .await
    }

    pub async fn get(&self, id: i64) -> Result<Option<Order>, tokio_rusqlite::Error> {
        self.conn.call(move |c| load(c, id)).await
    }

    /// Pending first (oldest first, so nothing is forgotten), then the rest, newest first.
    pub async fn list(&self) -> Result<Vec<OrderRow>, tokio_rusqlite::Error> {
        self.conn
            .call(|c| {
                let mut stmt = c.prepare(
                    "SELECT o.id, o.code, o.status, o.customer_name, o.total_cents, o.created_at,
                            (SELECT COALESCE(SUM(quantity), 0) FROM order_items WHERE order_id = o.id)
                     FROM orders o
                     ORDER BY (o.status = 'pending') DESC,
                              CASE WHEN o.status = 'pending' THEN o.created_at END ASC,
                              o.created_at DESC, o.id DESC
                     LIMIT ?1",
                )?;
                let rows = stmt
                    .query_map([LIST_LIMIT], |r| {
                        Ok(OrderRow {
                            id: r.get(0)?,
                            code: r.get(1)?,
                            status: status_of(r.get(2)?),
                            customer_name: r.get(3)?,
                            total_cents: r.get(4)?,
                            created_at: r.get(5)?,
                            item_count: r.get(6)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            })
            .await
    }

    pub async fn pending_count(&self) -> Result<i64, tokio_rusqlite::Error> {
        self.conn
            .call(|c| {
                c.query_row(
                    "SELECT COUNT(*) FROM orders WHERE status = 'pending'",
                    [],
                    |r| r.get(0),
                )
            })
            .await
    }

    /// Pending → confirmed, deducting stock. All or nothing: if any line lacks
    /// stock the transaction is rolled back and nothing changes. Calling it
    /// twice cannot deduct twice, because only `pending` orders are accepted.
    pub async fn confirm(&self, id: i64) -> Result<ConfirmOutcome, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                // IMMEDIATE takes the write lock up front, so the stock we
                // read cannot change before we write.
                let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let status: Option<String> = tx
                    .query_row("SELECT status FROM orders WHERE id = ?1", [id], |r| r.get(0))
                    .optional()?;
                let Some(status) = status else {
                    return Ok(ConfirmOutcome::NotFound);
                };
                let status = status_of(status);
                if status != OrderStatus::Pending {
                    return Ok(ConfirmOutcome::NotPending(status));
                }

                let items: Vec<(i64, i64, String, String)> = {
                    let mut stmt = tx.prepare(
                        "SELECT variant_id, quantity, product_name, variant_label
                         FROM order_items WHERE order_id = ?1 ORDER BY id",
                    )?;
                    stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                        .collect::<Result<Vec<_>, _>>()?
                };
                for (variant_id, qty, name, label) in items {
                    let changed = tx.execute(
                        "UPDATE variants SET stock = stock - ?1 WHERE id = ?2 AND stock >= ?1",
                        params![qty, variant_id],
                    )?;
                    if changed == 0 {
                        let available: i64 = tx
                            .query_row("SELECT stock FROM variants WHERE id = ?1", [variant_id], |r| r.get(0))
                            .optional()?
                            .unwrap_or(0);
                        // Dropping `tx` rolls back the lines already deducted.
                        return Ok(ConfirmOutcome::OutOfStock { name, label, wanted: qty, available });
                    }
                }
                tx.execute(
                    "UPDATE orders SET status = 'confirmed', confirmed_at = datetime('now') WHERE id = ?1",
                    [id],
                )?;
                tx.commit()?;
                Ok(ConfirmOutcome::Confirmed)
            })
            .await
    }

    /// Cancels a pending order (no stock was ever taken, so none is returned).
    /// Cancelling a confirmed order, which must give stock back, comes in phase 4.
    pub async fn cancel(&self, id: i64) -> Result<CancelOutcome, tokio_rusqlite::Error> {
        self.conn
            .call(move |c| {
                let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
                let status: Option<String> = tx
                    .query_row("SELECT status FROM orders WHERE id = ?1", [id], |r| {
                        r.get(0)
                    })
                    .optional()?;
                let Some(status) = status else {
                    return Ok(CancelOutcome::NotFound);
                };
                let status = status_of(status);
                if status != OrderStatus::Pending {
                    return Ok(CancelOutcome::NotPending(status));
                }
                tx.execute("UPDATE orders SET status = 'cancelled' WHERE id = ?1", [id])?;
                tx.commit()?;
                Ok(CancelOutcome::Cancelled)
            })
            .await
    }
}

fn load(c: &rusqlite::Connection, id: i64) -> Result<Option<Order>, rusqlite::Error> {
    let head = c
        .query_row(
            "SELECT code, status, customer_name, customer_phone, note, total_cents, created_at
             FROM orders WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((code, status, customer_name, customer_phone, note, total_cents, created_at)) = head
    else {
        return Ok(None);
    };
    let mut stmt = c.prepare(
        "SELECT variant_id, product_name, variant_label, unit_price_cents, quantity
         FROM order_items WHERE order_id = ?1 ORDER BY id",
    )?;
    let lines = stmt
        .query_map([id], |r| {
            Ok(OrderLine {
                variant_id: r.get(0)?,
                name: r.get(1)?,
                label: r.get(2)?,
                unit_price_cents: r.get(3)?,
                quantity: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Order {
        id,
        code,
        status: status_of(status),
        customer_name,
        customer_phone,
        note,
        total_cents,
        created_at,
        lines,
    }))
}

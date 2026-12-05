-- Phase 4: payment (Yape, marked by hand) and delivery.
-- One payment per order: the UNIQUE constraint is what makes "mark as paid"
-- safe against double clicks. Deposits/layaway are deliberately not modeled.

ALTER TABLE orders ADD COLUMN delivered_at TEXT;
ALTER TABLE orders ADD COLUMN cancelled_at TEXT;

CREATE TABLE payments (
    id           INTEGER PRIMARY KEY,
    order_id     INTEGER NOT NULL UNIQUE REFERENCES orders (id),
    method       TEXT    NOT NULL DEFAULT 'yape' CHECK (method IN ('yape')),
    amount_cents INTEGER NOT NULL CHECK (amount_cents >= 0),
    paid_at      TEXT    NOT NULL DEFAULT (datetime('now')),
    recorded_by  TEXT    NOT NULL
);

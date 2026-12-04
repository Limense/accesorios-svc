-- Phase 3: orders. A public order starts as 'pending' and never touches stock;
-- confirming it (admin) deducts stock. 'delivered' is used from phase 4.

CREATE TABLE orders (
    id             INTEGER PRIMARY KEY,
    code           TEXT    NOT NULL UNIQUE,
    status         TEXT    NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'confirmed', 'delivered', 'cancelled')),
    customer_name  TEXT    NOT NULL,
    customer_phone TEXT    NOT NULL,
    note           TEXT    NOT NULL DEFAULT '',
    total_cents    INTEGER NOT NULL CHECK (total_cents >= 0),
    created_at     TEXT    NOT NULL DEFAULT (datetime('now')),
    confirmed_at   TEXT
);

CREATE INDEX idx_orders_status_created ON orders (status, created_at);

-- Name, size and price are copied at the time of sale: editing or hiding a
-- product later must not rewrite history.
CREATE TABLE order_items (
    id               INTEGER PRIMARY KEY,
    order_id         INTEGER NOT NULL REFERENCES orders (id) ON DELETE CASCADE,
    variant_id       INTEGER NOT NULL REFERENCES variants (id),
    product_name     TEXT    NOT NULL,
    variant_label    TEXT    NOT NULL DEFAULT '',
    unit_price_cents INTEGER NOT NULL CHECK (unit_price_cents >= 0),
    quantity         INTEGER NOT NULL CHECK (quantity > 0),
    UNIQUE (order_id, variant_id)
);

-- Phase 1: catalog tables. Orders, payments and users arrive in later phases,
-- each in its own migration. Never edit a published migration: add a new one.

CREATE TABLE products (
    id          INTEGER PRIMARY KEY,
    slug        TEXT    NOT NULL UNIQUE,
    category    TEXT    NOT NULL,
    name        TEXT    NOT NULL,
    price_cents INTEGER NOT NULL CHECK (price_cents >= 0),
    photo       TEXT,
    active      INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
    created_at  TEXT    NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_products_category ON products (category);

-- Stock lives per variant. A product without sizes has exactly one variant
-- whose label is the empty string (SQLite treats NULLs as distinct in UNIQUE
-- constraints, so an empty string keeps "one variant per label" enforceable).
CREATE TABLE variants (
    id         INTEGER PRIMARY KEY,
    product_id INTEGER NOT NULL REFERENCES products (id) ON DELETE CASCADE,
    label      TEXT    NOT NULL DEFAULT '',
    stock      INTEGER NOT NULL CHECK (stock >= 0),
    UNIQUE (product_id, label)
);

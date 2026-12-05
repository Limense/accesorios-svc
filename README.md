# accesorios-svc

[Español](README.es.md)

A small, fast online store engine for jewelry and accessory shops: catalog, orders and cash close.
Orders go out through WhatsApp and payments are confirmed by hand (Yape, Peru).

- Single Rust binary (Axum + Maud) with SQLite. No separate database server, no Node in production.
- Low memory use by design; architecture inspired by [cnsv-kiosco](https://github.com/FernandoYZ/cnsv-kiosco).
- Store name, WhatsApp number, currency, language and colors come from configuration, not code.
- Spanish first, English ready.

**Status:** under construction. See [docs/PLAN.md](docs/PLAN.md) (Spanish) for scope and phases.

## Configuration

Copy `config/store.example.toml` to `config/store.toml` and edit it. Sample data lives in `examples/`.

## Admin panel

```sh
cargo run -- create-user carla   # asks for the password (hidden); reset with set-password
cargo run                        # then open /admin/login
```

There is no public sign-up: accounts are created from the command line only.
Environment variables (all optional): `DATABASE_PATH`, `BIND_ADDR`, `SESSION_SECRET`
(otherwise a `session.key` file is created next to the database), `UPLOADS_DIR`
(public product photos) and `ORIGINALS_DIR` (private, never served).

## Orders

Shoppers fill a cart in the browser, place a pending order and are sent to WhatsApp with its code.
In `/admin/pedidos` the owner confirms it (stock is deducted then, all or nothing), records the Yape payment
(one per order, for the full total), marks it delivered, or cancels it (a confirmed order gets its stock back, once).
Orders can be filtered (pending, confirmed, unpaid, delivered, cancelled). Dates are shown in the shop's
`timezone` (IANA name in `config/store.toml`, default `America/Lima`).

## Backups

`accesorios-svc backup [folder]` saves the database and the photos into `<folder>/<date-time>/`
(default `backups/`). It is safe while the server runs and checks the copy before reporting success.
To restore: stop the service, put `store.db` back as the database file and the `uploads/` and `originals/` folders in place.

## Tests

`cargo test` for the Rust tests; `cd e2e && npm ci && npx playwright install chromium && npx playwright test`
for the browser tests (build the binary first with `cargo build`).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Security reports: [SECURITY.md](SECURITY.md).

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

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Security reports: [SECURITY.md](SECURITY.md).

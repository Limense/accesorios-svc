# accesorios-svc

Configurable online store engine for small jewelry and accessory shops: catalog, orders and cash close.
Orders arrive through WhatsApp; payment is by Yape (Peru). Public portfolio project.
Architecture and low resource use are taken from github.com/FernandoYZ/cnsv-kiosco (not its business domain).

## Language rules
- Talk to the user in Spanish, informal and direct.
- Code, identifiers, table names, commits, PRs and issues: English.
- Text shown to shoppers and staff: Spanish by default, English ready (see i18n). Product names stay in Spanish.
- `docs/` notes for the owner are in Spanish. READMEs: `README.md` (English) and `README.es.md` (Spanish), kept in sync.

## Public repository: never commit
- Real store data, phone numbers, brand names, real photos, `config/store.toml`, secrets, the database.
- Everything private lives in `private/` and `config/store.toml` (both gitignored). Examples go in `examples/`.
- Brand name, WhatsApp number, currency, locale and colors come from `config/store.toml`, never from code.
- `private/` may not exist in a fresh clone; do not depend on it in code or CI.

## Stack
- Rust 1.100 (edition 2024), Axum 0.8, Tokio
- Maud for server-rendered HTML; vanilla JavaScript only for the cart and photo upload
- SQLite: rusqlite 0.43 (bundled) + tokio-rusqlite 0.10 + rusqlite_migration 2.9 (upgrade the three together)
- Tailwind CSS v4 standalone CLI; no Node in production (Node is for Playwright in development only)
- Single binary; static files embedded with rust-embed

## Scope and design
- The MVP is defined in `docs/PLAN.md`. Do not implement anything outside it without asking.
- `private/reference/original-catalog.html` (if present) is only the original idea; palette, layout and flow can improve.
- Mobile first, photo as the protagonist. Use the frontend-design plugin.
- Every new screen is checked with Playwright at 390 px and 1280 px.

## Architecture
Modular monolith by feature, like cnsv-kiosco: `handler` (HTTP) and `repository` (SQL);
`service` only where there is transactional logic.
Modules: `auth`, `catalog`, `products`, `orders`, `payments`, `daily_close`, `i18n`, `config`.

When porting code from cnsv-kiosco:
- argon2 0.6, hmac 0.13 and sha2 0.11 changed API compared with that repo: adapt and test.
- Rename cookies and `KIOSCO_*` variables; translate comments and identifiers to English.
- Keep: login rate limit by last `X-Forwarded-For` IP (Caddy), app listening on 127.0.0.1.

## i18n
- No literal user-facing text in handlers or templates: use keys from `locales/es.toml` and `locales/en.toml`.
- Spanish is complete in the MVP; English can lag, but a test must fail if the two files have different keys.
- Default locale comes from `config/store.toml`. Money is formatted from config, never hard-coded.

## Business rules
- Money is stored as integer cents (`i64`). Never `f64`.
- The server computes prices and totals and ignores whatever the browser sends.
- `order_items` stores the price at the time of sale.
- A public order enters as `pending` and does not touch stock.
- Confirming deducts stock in an `IMMEDIATE` transaction; if stock is short, nothing changes.
- Cancelling a confirmed order returns stock exactly once.
- Stock is per variant (product + label such as ring size). A product without sizes has one variant.
- Payments are idempotent against double submit.
- Open question: deposits / layaway. Do not implement without asking.

## Database
- Embedded forward-only migrations; never edit a published one.
- `foreign_keys=ON`, WAL, `CHECK` for non-negative stock and amounts.
- Binary commands: `create-user` and `import <file.json>` (schema in `examples/catalog.sample.json`; re-running must not duplicate).
- Tables: `products`, `variants`, `orders`, `order_items`, `payments`, `users`.

## Images
- Store the uploaded original and generate WebP variants (thumbnail and detail).
  AVIF only if measured CPU cost on the server is acceptable.
- Do not convert already-compressed photos: each recompression loses quality. SVG is for logos and icons, not photos.
- Process few images at a time to keep RAM low; `loading="lazy"` and explicit `width`/`height` on every `<img>`.

## GitHub flow
- `main` is protected: changes enter by pull request with green CI.
- One branch per phase (`phase/1-catalog`) and one issue per task; each PR closes its issues (`Closes #n`).
- Conventional Commits; releases with tag `vX.Y.Z` and notes from `CHANGELOG.md`.
- Templates live in `.github/`; do not change them without asking.

## Security
- Argon2id, signed session cookie, CSRF on every POST, rate limit on login and on order creation.
- Photos: send CSRF in a header, limit size, decode and re-encode on the server, generate file names on the server.
- Daily backup covers the database **and** uploaded photos.
- No secrets in the repository.

## Quality (before calling anything done)
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
- Every business rule has a test against a real SQLite database.
- Small commits.

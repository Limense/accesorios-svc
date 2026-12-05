# accesorios-svc

[English](README.md)

Motor de tienda en línea, pequeño y rápido, para joyería y accesorios: catálogo, pedidos y cierre de caja.
Los pedidos salen por WhatsApp y el pago (Yape, Perú) se confirma a mano.

- Un solo binario en Rust (Axum + Maud) con SQLite. Sin servidor de base de datos aparte ni Node en producción.
- Bajo consumo de memoria por diseño; arquitectura inspirada en [cnsv-kiosco](https://github.com/FernandoYZ/cnsv-kiosco).
- Nombre de la tienda, WhatsApp, moneda, idioma y colores salen de configuración, no del código.
- Español primero, inglés preparado.

**Estado:** en construcción. Alcance y fases en [docs/PLAN.md](docs/PLAN.md).

## Configuración

Copia `config/store.example.toml` a `config/store.toml` y edítalo. Los datos de ejemplo están en `examples/`.

## Panel de administración

```sh
cargo run -- create-user carla   # pide la contraseña (oculta); para cambiarla: set-password
cargo run                        # luego abre /admin/login
```

No hay registro público: las cuentas se crean solo por terminal. Variables de entorno (todas opcionales):
`DATABASE_PATH`, `BIND_ADDR`, `SESSION_SECRET` (si falta, se crea `session.key` junto a la base),
`UPLOADS_DIR` (fotos públicas) y `ORIGINALS_DIR` (privada, nunca se sirve).

## Pedidos

La clienta arma su carrito en el navegador, hace un pedido pendiente y pasa a WhatsApp con su código.
En `/admin/pedidos` la dueña lo confirma (recién ahí se descuenta el stock, todo o nada), registra el pago por Yape
(uno por pedido, por el total completo), lo marca entregado o lo anula (un pedido confirmado recupera su stock, una sola vez).
Los pedidos se filtran (pendientes, confirmados, por cobrar, entregados, anulados). Las fechas se muestran en la
`timezone` de la tienda (nombre IANA en `config/store.toml`, por defecto `America/Lima`).

## Respaldos

`accesorios-svc backup [carpeta]` guarda la base de datos y las fotos en `<carpeta>/<fecha-hora>/`
(por defecto `backups/`). Se puede usar con el servidor encendido y revisa la copia antes de dar el OK.
Para restaurar: detén el servicio, devuelve `store.db` como archivo de base de datos y las carpetas `uploads/` y `originals/` a su lugar.

## Pruebas

`cargo test` para las pruebas de Rust; `cd e2e && npm ci && npx playwright install chromium && npx playwright test`
para las de navegador (compila antes con `cargo build`).

## Contribuir

Ver [CONTRIBUTING.md](CONTRIBUTING.md). Reportes de seguridad: [SECURITY.md](SECURITY.md).

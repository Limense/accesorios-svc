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

## Contribuir

Ver [CONTRIBUTING.md](CONTRIBUTING.md). Reportes de seguridad: [SECURITY.md](SECURITY.md).

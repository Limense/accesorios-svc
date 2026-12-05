# MVP

Objetivo: una clienta pide desde el celular y la dueña gestiona el pedido de principio a fin.

## Dentro
- Catálogo con categorías y buscador, página por producto, carrito que sobrevive a recargar.
- Pedido con código y datos de contacto, y apertura de WhatsApp.
- Panel: login, productos, variantes, stock, una foto por producto.
- Pedidos: pendiente → confirmado → entregado, o anulado. Pago por Yape marcado aparte.
- Configuración de la tienda por archivo (nombre, WhatsApp, moneda, idioma, colores).
- Textos en español, centralizados y listos para inglés.
- Respaldo diario (base y fotos) y despliegue.

## Fuera (para después)
Interfaz en inglés completa, favoritos, cupones, ofertas, adelantos, comprobante como imagen, varias fotos, reportes.

## Fases
Una por sesión. Terminada = criterio cumplido, tests en verde y commit.

- [x] 1. Base y catálogo. Listo si: `cargo run -- import examples/catalog.sample.json` carga los productos de
      ejemplo sin duplicar al repetir, el catálogo se ve en celular y escritorio, los textos salen de
      `locales/` y `/health` responde.
- [x] 2. Panel. Listo si: `create-user` funciona, sin sesión no se entra y se puede crear un producto con foto y stock.
- [x] 3. Pedidos. Listo si: el total lo calcula el servidor, confirmar descuenta stock una vez y sin stock suficiente no cambia nada.
- [x] 4. Entrega y pago. Listo si: se marca pagado y entregado y anular devuelve stock una sola vez.
- [ ] 5. Producción (5a: e2e, CI, respaldo, assets versionados — hecho; 5b: despliegue — pendiente). Listo si: hay pruebas e2e en `e2e/` (Playwright Test), CI, respaldo probado
      restaurando y despliegue (primero `scp` + systemd + Caddy; luego por tag con Actions).

## GitHub (práctica para el examen GH-900)
- [ ] Crear el repo público y subir `main`.
- [ ] Elegir una licencia (decisión del dueño del repo).
- [ ] Un issue por fase y un tablero (Projects) con Por hacer, En curso y Hecho.
- [ ] Proteger `main` con una regla que exija PR y CI en verde.
- [ ] Activar Dependabot y las alertas de secretos.
- [ ] Trabajar cada fase en su rama y cerrarla con un PR.
- [ ] Publicar un release `v0.1.0` al terminar el MVP.

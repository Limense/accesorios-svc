# Fase 4 — Entrega y pago (guía)

Listo si: se marca pagado y entregado y anular devuelve stock una sola vez.

## Qué se agregó
- **Marcar pagado (Yape)**: un pago por pedido, por el total que guarda el servidor. El monto nunca viene del formulario.
- **Entregar**: de confirmado a entregado. No exige pago (a veces se cobra al entregar) y no toca el stock.
- **Anular**: vale para pendiente y confirmado. Si estaba confirmado, devuelve el stock. Entregado o anulado ya no se anula.
- **Filtros** en `/admin/pedidos?f=`: todos, pendientes, confirmados, por cobrar, entregados, anulados.
- **Zona horaria**: `timezone = "America/Lima"` en `config/store.toml`. SQLite guarda UTC; solo se convierte al mostrar (crate `jiff`).

## Cómo se garantiza "una sola vez"
- **Pago**: `payments.order_id` es `UNIQUE` y se inserta con `ON CONFLICT DO NOTHING`. Si haces doble clic, la segunda vez devuelve `AlreadyPaid`.
- **Stock al anular**: el cambio de estado y la devolución ocurren en la misma transacción `IMMEDIATE`, comprobando antes el estado. La segunda anulación ve "anulado" y no devuelve nada.
- Hay pruebas con dos peticiones simultáneas (`tokio::join!`) para ambos casos.

## Decisiones
- Sin adelantos ni pagos parciales (fuera del MVP).
- Anular un pedido pagado no devuelve plata: el panel avisa que hay que devolver el Yape a mano. El registro del pago se conserva para la contabilidad.
- `OrderFilter::condition()` devuelve textos SQL fijos; el valor de `?f=` nunca se mete en la consulta (uno desconocido cae en "todos").
- Migración `004_payments.sql`: columnas `delivered_at`, `cancelled_at` y tabla `payments`.
- Dependencia nueva: `jiff` (se descartó `chrono-tz` porque `cargo deny` lo marca como sin mantenimiento).

## Cómo probar
```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo run
```
A mano: haz un pedido → confirma → "Marcar como pagado" (el botón desaparece) → "Marcar como entregado". Con otro pedido confirmado, anula y revisa que el stock volvió.
Recuerda recargar con Ctrl+Shift+R para que tome el CSS nuevo.

## Fuera de esta fase
Adelantos, reembolsos automáticos, cierre de caja con reportes, roles.

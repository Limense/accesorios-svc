# Guía de la fase 3 (para aprender)

Carrito, pedido público y panel de pedidos. La regla de oro: **el navegador propone, el servidor decide.**

## El viaje de un pedido
1. **Ficha del producto** (`catalog/views.rs`): elige talla y pulsa "Agregar". `static/cart.js` guarda
   `{v: id_de_variante, q: cantidad}` en `localStorage`. Solo ids y cantidades: nunca precios ni nombres.
2. **`/carrito`**: la página pide `/carrito/lineas?i=12.1,15.2` y el **servidor** devuelve el HTML de las
   líneas con nombre, precio y total leídos de la base. El JS solo lo inserta y maneja los botones `+`, `−` y "Quitar".
3. **`POST /pedido`**: llegan `items`, nombre, celular y nota. El servidor:
   limita por IP (10 pedidos cada 10 min) → valida el carrito → valida datos → **en una transacción** lee el
   precio de cada variante, suma el total (con `checked_mul`/`checked_add`, sin desbordes) y guarda el pedido.
   Si algo falla, no queda nada a medias. Cualquier `price` o `total` que mande el navegador se ignora (hay test).
4. **`/pedido/{codigo}`**: muestra el código (6 caracteres sin `0/O/1/I`, para dictarlo sin confundirse), el resumen y
   un botón a `wa.me/<número de la tienda>?text=...` con el pedido escrito. Ahí el JS vacía el carrito.
5. **Panel → `/admin/pedidos`**: la dueña ve los pendientes primero (el más antiguo arriba, para no olvidar ninguno),
   abre uno, escribe a la clienta por WhatsApp y **confirma** o **anula**.

## Reglas de negocio (cada una tiene test contra SQLite real)
- Un pedido público **nace `pending` y no toca el stock**. Se puede pedir más de lo que hay: el stock se valida al confirmar.
- **Confirmar** corre en una transacción `IMMEDIATE`: toma el candado de escritura al inicio, así el stock que lee
  no puede cambiar antes de escribir. Por cada línea hace `UPDATE ... SET stock = stock - ? WHERE id = ? AND stock >= ?`;
  si alguna no alcanza, **se deshace todo** (también las líneas que sí alcanzaban) y se dice qué producto falta.
- Confirmar dos veces no descuenta dos veces: solo se acepta un pedido en estado `pending`.
- `order_items` **copia nombre, talla y precio** al vender. Si luego cambias el precio o renombras el producto, el pedido viejo no se altera.
- **Anular** solo funciona con pedidos pendientes (no hay stock que devolver). Anular uno ya confirmado, que sí debe devolver stock una sola vez, es de la fase 4.
- Un producto oculto o inexistente en el carrito rechaza el pedido completo.

## Seguridad
- Todo texto que escribe la clienta (nombre, nota) se escapa con Maud al mostrarse, en la tienda y en el panel (hay test con `<script>`).
- La página pública del pedido **no muestra** nombre ni celular: el código es la "llave" y solo revela productos y total.
- El celular se normaliza a dígitos (8 a 15). Si son 9 dígitos, el enlace del panel le antepone el código de país de la tienda.
- El formulario público no lleva CSRF porque no hay sesión que abusar; lo protege el límite por IP. Las acciones del panel sí exigen CSRF (hay test).
- El JS inserta con `innerHTML` solo HTML que el propio servidor generó y escapó.

## Decisiones que conviene entender
- **Carrito en `localStorage` y no en el servidor**: sin tabla de carritos abandonados y sin sesión para clientas anónimas.
  Costo: sin JavaScript no hay carrito (se avisa con `<noscript>`).
- **Se reutilizó el limitador de login** (`LoginLimiter::with_limits`) para los pedidos en vez de escribir otro.
- **Fechas en UTC**: el panel muestra la hora tal como se guarda. Cuando llegue el cierre de caja (fase 4) hará falta una zona horaria en la configuración.

## Cómo probar
```sh
cargo test                        # 173 pruebas
cargo clippy --all-targets -- -D warnings
cargo run                         # http://127.0.0.1:3000
```
Flujo a mano: agrega productos → `/carrito` → haz el pedido → entra a `/admin/login` → `/admin/pedidos` → confirma y revisa que el stock bajó.

## Fuera de esta fase (a propósito)
Marcar pagado/entregado, devolver stock al anular un pedido confirmado (fase 4), adelantos, cupones y varias fotos.

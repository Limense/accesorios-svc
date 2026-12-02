# Guía de la fase 1 (para aprender)

Qué hay y por qué, en el orden en que viaja una petición.

## El viaje de una visita a `/tienda?q=corazon`
1. **`main.rs`** arranca: lee `DATABASE_PATH` y `BIND_ADDR`, abre la base y levanta Axum.
   Con `import <archivo>` no levanta servidor: solo carga el catálogo y termina.
2. **`web/mod.rs`** es el router: une las rutas del catálogo, `/health`, `/static/*` (archivos
   embebidos en el binario con rust-embed) y `/uploads` (fotos que sube la tienda, fuera del binario).
3. **`catalog/handler.rs`** recibe la petición, limpia el `q` (recorta y limita a 80 caracteres),
   ignora categorías desconocidas y pide los datos al repositorio.
4. **`catalog/repository.rs`** es el único lugar con SQL del catálogo. Un handler nunca escribe SQL.
5. **`catalog/views.rs` + `web/layout.rs`** arman el HTML con Maud. Cada texto sale de
   `locales/es.toml` o `en.toml` mediante `t("clave")`; nada de texto suelto en plantillas.
6. Maud **escapa** todo por defecto, así un nombre como `<script>` no se ejecuta (hay un test).

## Decisiones que conviene entender
- **Dinero en céntimos enteros** (`price_cents`): 1300 = S/ 13.00. Nunca `f64`, para no tener 0.1+0.2.
- **Migraciones solo hacia adelante** (`migrations/001_init.sql`): nunca se edita una ya aplicada; se agrega la 002.
- **Importar es idempotente**: se busca por `slug`; si existe se actualiza precio/nombre pero
  **no se pisa el stock** (la tienda ya pudo vender) ni la foto subida. Todo va en una transacción:
  si algo falla, no queda nada a medias.
- **`ON CONFLICT DO NOTHING` y no `INSERT OR IGNORE`**: este último también ignora los errores de
  `CHECK` (por ejemplo stock negativo). Lo descubrió un test; es la razón de tener tests.
- **Variante sin talla = etiqueta vacía `''`**, para que `UNIQUE(product_id, label)` funcione
  (en SQL `NULL` nunca es igual a `NULL`).
- **Colores validados `#RRGGBB`** antes de ponerlos en un `<style>`: evita inyección de CSS desde la config.
- **`static/app.css` se commitea**: así quien clona el repo ejecuta `cargo run` sin instalar Tailwind.
  Solo regeneras el CSS cuando cambias estilos (`scripts/css.ps1`).
- **Fuentes propias** (Fraunces y Manrope, licencia OFL) en vez de Google Fonts: más rápido y sin
  enviar datos del visitante a terceros.
- **Menú móvil con `popover` nativo**: cero JavaScript.

## Cómo probar
```powershell
cargo test                      # 38 pruebas
cargo clippy --all-targets -- -D warnings
cargo run -- import examples/catalog.sample.json   # repítelo: no duplica
cargo run                       # http://127.0.0.1:3000
```

## Aún no existe (a propósito)
Carrito, pedidos y panel llegan en las fases 2 y 3. No hay CSP todavía (fase 5).

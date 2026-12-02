# Guía de la fase 2 (para aprender)

Panel de administración: usuarios, sesión, productos y fotos.

## Usuarios y contraseñas
- **Solo se crean por terminal**: `cargo run -- create-user carla` pide la contraseña oculta (dos veces).
  No hay registro público. Si se olvida: `cargo run -- set-password carla`.
- **Argon2id** guarda la contraseña (nunca el texto). Es lento a propósito: frena adivinar por fuerza bruta.
  Corre en `spawn_blocking` para no frenar a los demás visitantes.
- Si el usuario no existe, igual se hace un cálculo "de mentira": así no se nota por el tiempo ni por el
  mensaje si un usuario existe (el error es siempre el mismo).

## Sesión sin tabla
- La cookie `store_session` lleva `usuario.expira.nonce.firma`. La firma es **HMAC-SHA256** con un secreto
  del servidor, así que nadie puede fabricarla ni cambiarla. Dura 7 días y no hay tabla de sesiones.
- Cookie `HttpOnly` (JavaScript no la lee), `SameSite=Lax`, `Path=/admin` y `Secure` cuando llega por HTTPS
  (Caddy envía `X-Forwarded-Proto`).
- En cada petición se confirma que el usuario aún exista: borrarlo cierra sus sesiones.
- El secreto sale de `SESSION_SECRET` o de `database/session.key` (se crea solo, permisos 0600).

## CSRF y fuerza bruta
- Cada formulario lleva un token derivado de la sesión (HMAC). Un POST sin token válido da 403 y no cambia nada.
- 5 intentos fallidos por IP en 15 minutos → 429 con `Retry-After`. Se cuenta en memoria
  (si reinicias el servidor se borra; para este tamaño de tienda basta).

## Productos
- El formulario se lee como pares clave/valor (`FormData`), porque las tallas son filas repetidas.
- El precio se escribe en soles (`13`, `13.5`, `13,50`) y se guarda en **céntimos enteros**. Rechaza `13.` o `gratis`.
- El `slug` se genera del nombre y **no cambia al editar** (el enlace público no se rompe). Si ya existe, `-2`, `-3`…
- Editar es **una transacción**: si falla una talla repetida, no se guarda nada (hay test).
- Cada fila de stock lleva el id de la variante **y se valida que sea de ese producto**: no se puede
  tocar el stock de otro producto manipulando el formulario (hay test).
- Ocultar un producto lo saca de la tienda pero se sigue viendo en el panel.
- Las categorías salen de las claves `category.*` de `locales/`; agregar una es cambiar un `.toml`.

## Fotos
1. El navegador envía los bytes de la imagen tal cual (sin `multipart`) con el token en `X-CSRF-Token` (`static/admin.js`).
2. El servidor **no confía en el nombre ni en el tipo** que dice el cliente: detecta el formato real
   (solo JPG, PNG o WebP; un SVG o un `.php` disfrazado se rechaza).
3. Límites contra "bombas de descompresión": 8 MB de archivo y 8000 px por lado.
4. Se aplica la **rotación EXIF** (las fotos del celular vienen "de lado" con una etiqueta) y se
   recodifica a **WebP**: detalle (máx. 1200×1500) y miniatura (máx. 640×800), sin agrandar nunca.
5. Recodificar elimina el EXIF (ubicación GPS, modelo del equipo) de lo que se publica.
6. El **original** se guarda en `database/originals/`, fuera de la carpeta pública. Si algún día hace falta
   regenerar tamaños, está ahí; nadie puede pedirlo por la web (hay test).
7. Los nombres son 32 caracteres hex al azar, generados por el servidor: nadie escoge dónde se escribe.
   Como nunca se reutilizan, `/uploads` se sirve con caché de un año (`immutable`).
8. Se procesa **una foto a la vez** (semáforo): decodificar gasta memoria y el VPS es pequeño.
9. Al reemplazar, se borran los archivos públicos anteriores (los originales se conservan).

## Endurecimiento
- `unsafe` prohibido en todo el código (`[lints.rust] unsafe_code = "forbid"`).
- Cuerpos de petición de máximo 64 KB (solo la subida de foto admite 8 MB) y plazo de 30 s
  (120 s para la foto, por conexiones lentas).
- `cargo deny` en CI: vulnerabilidades, crates retiradas, licencias y orígenes desconocidos.
  Ya cazó una dependencia retirada (`pin-project-lite`) que se actualizó.

## Cómo probar
```sh
cargo test                       # unitarias + integración (120 pruebas)
cargo clippy --all-targets -- -D warnings
cargo deny check                 # si lo tienes instalado: cargo install cargo-deny --locked
cargo run -- import examples/catalog.sample.json
cargo run -- create-user carla
cargo run                        # http://127.0.0.1:3000/admin/login
```
En desarrollo puedes separar datos de prueba: `DATABASE_PATH=/tmp/dev/store.db UPLOADS_DIR=/tmp/dev/uploads cargo run`.

## Fuera de esta fase (a propósito)
Registro público, recuperar contraseña por web, varios roles, cambiar contraseña desde la web y borrar tallas.

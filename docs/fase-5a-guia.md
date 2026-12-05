# Fase 5a — Pruebas e2e, respaldo y assets versionados (guía)

## Qué se agregó
1. **Pruebas e2e (`e2e/`)**: Playwright Test maneja un Chrome de verdad contra el binario real, con una tienda nueva en cada corrida.
   Cubre: páginas públicas, panel cerrado a visitas, login con clave mala, pedido de una clienta (carrito → WhatsApp), confirmar → pagar → entregar con el stock bajando una vez,
   filtros, anular un confirmado devolviendo stock, y que un nombre con HTML no se ejecute en el panel.
2. **CI**: nuevo job `e2e` en `.github/workflows/ci.yml` (compila, instala Chromium, corre las pruebas y sube el reporte si algo falla).
3. **Respaldo**: `accesorios-svc backup [carpeta]`. Copia la base con `VACUUM INTO` (consistente aunque el servidor esté encendido), revisa la copia con `PRAGMA integrity_check` y copia `uploads/` y `originals/`.
   `tests/backup.rs` restaura un respaldo de verdad: guarda, cambia el stock, abre la copia como base y comprueba que el stock vuelve a lo anterior.
4. **Assets versionados**: el CSS y los JS se enlazan como `/static/app.css?v=<hash del contenido>`. Con el hash correcto el navegador los guarda un año (`immutable`);
   si cambian, cambia la URL. Se acabó el Ctrl+Shift+R.
5. **`create-user --password-stdin`**: crea el admin leyendo la clave de la entrada estándar (sirve para scripts, como las pruebas e2e y luego el despliegue).
6. El login ahora lleva a **Pedidos** en vez de Productos.

## Cómo probar
```sh
cargo test
cargo build && cd e2e && npm ci && npx playwright install chromium && npx playwright test
cargo run -- backup            # crea backups/<fecha-hora>/
```

## Restaurar (a mano)
1. Detén el servicio.
2. Copia `backups/<fecha>/store.db` a `database/store.db` (borra antes `store.db-wal` y `store.db-shm` si existen).
3. Devuelve `uploads/` y `originals/` a su sitio.
4. Arranca el servicio. `session.key` no va en el respaldo: si lo pierdes, solo se cierran las sesiones abiertas.

## Decisiones
- Las pruebas e2e comparten una tienda y corren en orden (un solo worker): cada prueba deja todo listo para la siguiente.
- Se prueba con un viewport de celular, porque así compran las clientas.
- No hay comando `restore`: restaurar es raro y delicado; mejor un paso manual consciente, probado por el test.
- Borrar respaldos viejos no es parte de la app: en 5b se programa con cron (`find ... -mtime`).

## Fuera de esta fase
Despliegue con systemd + Caddy y por tag con Actions (5b).

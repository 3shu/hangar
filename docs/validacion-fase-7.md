# Validación de la Fase 7

## Activity Center, redacción y retención (ADR-015)

Automatizada: `cd src-tauri && cargo test --lib redact activity::`. Incluye la prueba
canaria (`canario_ausente_de_logs_y_base`): el secreto pasa por `tracing`, la
actividad y `transfers.error`, y no aparece en ningún archivo del directorio de datos.

Manual con `pnpm tauri dev`:

1. Conectar y desconectar la VPN, abrir un SSH, levantar un túnel, hacer una
   transferencia y un fetch: cada acción aparece en «Actividad» con su entidad y su estado.
2. Un push contra `https://u:CANARIO@…` muestra el error con `***`, y
   `grep -r CANARIO ~/Library/Application\ Support/dev.hangar.app ~/Library/Logs/dev.hangar.app`
   no encuentra nada.
3. La retención en 1 día se conserva tras reiniciar.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | Recorrido completo. |

## Exportación e importación de configuración (ADR-016)

Automatizada: `cd src-tauri && cargo test --lib config::` (ida y vuelta en base vacía,
doble importación sin duplicados, avisos por llave/perfil/repo ausentes, elementos
inválidos, formato y versión, 0600 y confirmación al sobrescribir).

Manual con `pnpm tauri dev`:

1. Exportar a un `.json`: permisos `-rw-------`; repetir pide confirmación.
2. El JSON no contiene historial, actividad ni credenciales.
3. Importar el mismo archivo: todo sale como «Omitido», sin duplicados.
4. Borrar un servidor e importar: vuelve a aparecer sin reiniciar, con sus túneles apagados.
5. Un archivo que no es una configuración de Hangar se rechaza.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | La lista no se recargaba tras importar (19c9bdb). |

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

## Capabilities por ventana y sesiones ligadas a su ventana (ADR-017)

Automatizada: `pnpm test` (cada ventana solo usa comandos concedidos) y
`cd src-tauri && cargo test --lib` (`build.rs` coincide con `collect_commands!`;
`otra_ventana_no_puede_usar_la_sesion` y
`destruir_una_ventana_cierra_todas_sus_sesiones_y_solo_esas`).

Manual con `pnpm tauri dev`:

1. La ventana principal, la compacta, el launcher y una ventana de terminal funcionan como antes.
2. Con dos ventanas de terminal, cada una responde a lo suyo; cerrar una no afecta a la otra.
3. En el inspector de una ventana `term-*` (no en la terminal),
   `window.__TAURI_INTERNALS__.invoke('config_import', {path: '/tmp/x.json'})` se rechaza por el ACL.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-22 | OK | Revisión del usuario, sin fallos. Paso 3: `config_import not allowed on window "term-13-1"`; en `main` sí se ejecuta. |

## Una conexión SSH por terminal (ADR-018)

Automatizada, con Docker (`colima start`), cada prueba por separado:
`cd src-tauri && cargo test --lib -- --ignored <prueba>`, con `contenedor_sshd`,
`terminal_ssh_contenedor`, `dos_pestanas_contenedor`, `rsync_contenedor`,
`tunel_local_contenedor` y `vertical_slice_contenedor`. El CI no las ejecuta.

Manual con `pnpm tauri dev`: abrir dos terminales al mismo servidor y cerrar la primera;
la segunda sigue respondiendo. Al abrir la segunda aparece «ControlSocket … already
exists, disabling multiplexing»: es el aviso esperado, no un error.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-22 | OK | Las seis pruebas con contenedor y la prueba manual del usuario, sin fallos. |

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

## Criterios de la sección 14 sin resultado anotado

Los demás criterios ya tienen una prueba automática o una validación manual en este
documento o en los de las fases 5 y 6. Las horas de los logs son UTC.

### Cambio de host key al abrir una terminal

Automatizada, con Docker: `cd src-tauri && cargo test --lib -- --ignored host_key_cambiada_contenedor`.
La terminal muestra el aviso de `ssh`, la sesión termina sin abrir shell y `known_hosts` no cambia.
El CI no la ejecuta.

### VPN tras un cierre abrupto

Comprobado en los logs del 2026-12-22: tras reiniciar la app sin pasar por la salida normal,
Hangar adopta el `openvpn` vivo y muestra «Conectada» (última vez, 20:53:12), y desde ahí la
desconexión funciona (22:03:10).

### Pasos manuales

1. **Launcher (cierra también la puerta de la Fase 6).** Salir de la versión de desarrollo,
   ejecutar `pnpm tauri build` y abrir `src-tauri/target/release/bundle/macos/Hangar.app`.
   Abrir y cerrar el launcher 20 veces con el atajo. Después:
   `grep -h "launcher abierto" ~/Library/Logs/dev.hangar.app/*.log | tail -20 | sed 's/.*ms=//' | sort -n`.
   La mediana está entre las líneas 10 y 11; el peor caso es la última. Todas por debajo de 150.
2. **Caída de la VPN.** Con la VPN conectada, ejecutar `date -u +%T` y quitar enseguida toda la
   red (Wi-Fi y cable). Debe pasar a «Reconectando» en menos de 5 s; el log lo registra como
   `VpnNoNetwork`. Al volver la red, reconecta sola.
3. **Suspensión con SSH abierto.** Con la VPN y una terminal SSH abiertas, suspender al menos
   5 minutos y reactivar. La VPN reconecta. A los 90 s, la terminal responde o muestra que
   terminó; no puede quedarse muda y sin aviso. La parte de la VPN ya consta en los logs
   (2026-12-22 23:35:35, conectada de nuevo en 6 s).
4. **Ventana oculta durante una transferencia.** Iniciar la subida de un archivo grande
   (`mkfile 1g /tmp/hangar-1g`), cerrar la ventana principal y volver a mostrarla desde el Dock
   al cabo de un rato. La transferencia siguió y termina como completada.

| Fecha | Criterio | Resultado | Notas |
|-------|----------|-----------|-------|
| 2026-12-23 | Cambio de host key en la terminal | OK | Con `StrictHostKeyChecking=no` la prueba falla, como debe. |
| 2026-12-23 | VPN tras cierre abrupto | OK | Por los logs del 2026-12-22. |
| 2026-12-23 | Launcher | OK | App compilada, 20 aperturas: mediana 9 ms, peor 10 ms. |
| 2026-12-23 | Caída de la VPN | OK | Comprobado por el usuario. |
| 2026-12-23 | Suspensión con SSH abierto | OK | Comprobado por el usuario. |
| 2026-12-23 | Ventana oculta en una transferencia | OK | Comprobado por el usuario. |

## Firma estable (ADR-008)

1. Compilar dos versiones: `pnpm tauri build --bundles app` y otra vez con `--config '{"version":"0.1.1"}'`.
2. `codesign -d -r- Hangar.app` da el mismo requisito en ambas, aunque su `CDHash` cambie.
3. Conectar la VPN con la primera (Keychain puede preguntar: «Permitir siempre») y luego con
   la segunda: el llavero no pregunta. La clave de administrador de OpenVPN es otro permiso.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-23 | OK | Con la segunda versión solo se pidió la clave de administrador. |

## Touch ID al conectar la VPN (ADR-019)

Con Touch ID activado para `sudo`, conectar y desconectar: con la huella; otra vez, y debe volver
a pedir autorización; cancelando la huella y escribiendo la contraseña en la segunda ventana; y
con la tapa cerrada, que pide la contraseña directamente.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-23 | OK | Las cuatro conexiones, comprobadas por el usuario con `pnpm tauri dev`. |

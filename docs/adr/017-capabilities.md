# ADR-017: Endurecimiento de capabilities y CSP

**Estado:** Aceptado (Fase 7, 2026-12-14).

## Contexto
La Fase 7 pide endurecer las capacidades de Tauri (spec 13), y CLAUDE.md fija «capabilities mínimas por ventana». La auditoría del código de `tauri` 2.13.0 (`webview/mod.rs`, `on_message`) y de `tauri-build` 2.8.0 encontró lo siguiente:

1. **Todos los comandos de la app están abiertos para todas las ventanas.** Tauri solo aplica el ACL a los comandos propios si la app declara un manifiesto con `AppManifest::commands`, y `build.rs` no lo declara. Las dos capabilities (`default` y `launcher`) solo filtran los permisos de los plugins. Hoy el launcher o una ventana de terminal pueden llamar a `config_import`, `key_register`, `vpn_import` o `terminal_write`.
2. **`core:default` concede mucho más de lo que se usa.** El frontend solo escucha eventos (los de tauri-specta usan `listen` y `unlisten`), y la etiqueta de la ventana se lee sin IPC. En cambio, `core:default` permite, entre otras cosas:
   - `event:allow-emit` y `allow-emit-to`: cualquier ventana podría emitir un `VpnStatus` falso a las demás;
   - `image:allow-from-path`: leer imágenes de cualquier ruta;
   - `tray:allow-new` y `menu:allow-set-as-app-menu`: crear bandejas y menús desde JavaScript;
   - `webview:allow-internal-toggle-devtools`.
3. **El uso real de comandos por ventana**, sacado de los imports del frontend:

   | Ventana | Comandos |
   |---------|----------|
   | `main` | 53 (todo el inventario, la VPN, los terminales en pestañas, los repos, la actividad y la configuración) |
   | `compact` | 10: `vpn_*` (estado, perfiles, credenciales, conectar y desconectar), `server_list`, `terminal_window_open`, `window_show_main`, `app_quit` y `system_ui_language` |
   | `launcher` | 13: los de `compact` más `launcher_hide`, `repo_list` y `repo_open_editor` |
   | `term-*` | 8: `terminal_open`, `terminal_open_ssh`, `repo_open_terminal`, `terminal_write`, `terminal_resize`, `terminal_ack`, `terminal_attach` y `system_ui_language` |

   `app_info` está registrado pero ya no lo usa ninguna ventana: es un resto de la Fase 0.
4. **La CSP es correcta:** no admite contenido remoto, scripts inline ni `eval`, y el IPC se limita a `ipc:`. `style-src 'unsafe-inline'` hace falta para los estilos que ponen React y xterm. `withGlobalTauri` está desactivado y las devtools no se compilan en release.

## Decisión
1. **Manifiesto de comandos:** `build.rs` pasa a `tauri_build::try_build` con `AppManifest::new().commands(COMMANDS)`, con los mismos nombres que `collect_commands!`. Desde ese momento, cada comando necesita un `allow-<comando>` en la capability de la ventana que lo usa. Lo que no está concedido se rechaza.
2. **Una capability por tipo de ventana:** `main.json`, `compact.json`, `launcher.json` y `terminal.json` (`term-*`). Cada una lleva `core:event:allow-listen` y `core:event:allow-unlisten` (salvo el launcher, que no escucha eventos) y solo los `allow-*` de su tabla. `core:default` desaparece de todas.
3. **Se borra `app_info`.**
4. **CSP:** queda igual.
5. **Pruebas que impiden que se desincronicen:**
   - Una prueba de Rust comprueba que la lista de `build.rs` y `collect_commands!` tienen los mismos comandos. Sin ella, un comando nuevo quedaría rechazado en tiempo de ejecución sin que nada fallara al compilar.
   - Una prueba de Node (`capabilities.test.ts`) recorre los imports desde la vista de cada ventana y comprueba que cada `commands.x` que usa está concedido en su capability. Así, un permiso olvidado falla en `pnpm test` y no en la app.

## Alternativas descartadas
- **Mantener una capability común para `main`, `compact` y `term-*`:** es más simple, pero una terminal (que muestra la salida de servidores remotos) tendría acceso a la configuración, las llaves y la VPN.
- **Comprobar la ventana dentro de cada comando:** repite en Rust lo que el ACL de Tauri ya hace.
- **Una lista negra con `deny-*`:** se olvida al añadir comandos; la lista blanca falla de forma segura.
- **`app.security.freezePrototype`:** se probó y xterm 6 falla al cargar (`Attempted to assign to readonly property` en `xterm.mjs`), porque escribe en un prototipo. Se reconsidera si xterm lo admite.
- **Quitar `'unsafe-inline'` de `style-src`:** rompe xterm y los estilos de React a cambio de muy poco, porque los scripts ya están cerrados.

## Criterios de aceptación
- Con `pnpm tauri dev`, cada ventana funciona como antes: la principal (inventario, VPN, terminales, repos, actividad y configuración), la compacta (conectar la VPN y abrir un servidor), el launcher (buscar y ejecutar) y una ventana de terminal (ssh y terminal de un repo).
- Desde la consola de una ventana de terminal, un comando que no le corresponde (por ejemplo `configImport`) se rechaza con «not allowed by ACL».
- `pnpm test` falla si una ventana usa un comando que no está en su capability, y `cargo test` falla si `build.rs` y `collect_commands!` no coinciden.

## Consecuencias
- Cambia las capabilities y el `build.rs`: requiere revisión humana.
- Cada comando nuevo necesita tres cambios: `collect_commands!`, la lista de `build.rs` y la capability de su ventana. Las pruebas avisan si falta alguno.
- El ACL no distingue sesiones: con él solo, una ventana `term-*` podía escribir en la terminal de otra. Por eso cada sesión guarda la etiqueta de la ventana que la abrió, y escribir, redimensionar, confirmar, reconectar o cerrar desde otra ventana responde «la sesión no existe». Al destruirse una ventana `term-*` se cierran todas sus sesiones, también las locales y las de repos.

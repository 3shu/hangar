# ADR-014: Launcher y atajo global

**Estado:** Aceptado (Fase 6, 2026-12-14).

## Contexto
La Fase 6 pide un launcher que se abre con un atajo global (`⌘⇧K` por defecto, configurable) y que busca servidores, proyectos y acciones. Debe abrir en menos de 150 ms desde el atajo (spec 10 y 14). La spec ya fija que los atajos se guardan en la tabla `settings` de SQLite (spec 9) y que el launcher no necesita las mismas capabilities que la ventana principal (spec 8.7). La ventana compacta (ADR-013) mostró que en macOS una ventana puede aparecer sin recibir el foco.

## Decisión
1. **Atajo con `tauri-plugin-global-shortcut` (=2.4.1).** Usa `global-hotkey` 0.8, que en macOS registra el atajo con `RegisterEventHotKey` de Carbon y no pide permiso de Accesibilidad. Solo usa un `CGEventTap`, que sí lo pediría, para las teclas multimedia, así que esas teclas se rechazan como atajo. El atajo se registra en `setup`. Si el registro falla, Hangar arranca igual, queda un aviso en el log y la ventana principal lo indica. Carbon no siempre da error cuando otra app ya usa la misma combinación: en ese caso la detecta el usuario, porque el atajo no abre el launcher.
2. **Ventana `launcher` precalentada:** declarada en `tauri.conf.json`, oculta, sin bordes, centrada y siempre encima. Se carga al arrancar, así que abrirla es solo `show` y `set_focus`, con el reintento de foco del ADR-013. Se oculta con Esc, al perder el foco, al ejecutar un resultado y al pulsar el atajo otra vez.
3. **Búsqueda en el frontend.** Al mostrarse, el launcher pide `server_list`, `repo_list` y el estado de la VPN, y filtra en TypeScript con una coincidencia simple: todas las palabras de la consulta, sin distinguir mayúsculas ni acentos, ordenadas por posición. Son decenas de elementos: no hacen falta un índice ni un comando de búsqueda en Rust.
4. **Resultados y lo que hacen al pulsar Enter:**
   - Servidor → abre su ventana de terminal (`terminal_window_open`, ADR-013).
   - Proyecto → lo abre en VS Code (`repo_open_editor`).
   - Acciones → «Conectar VPN · perfil», una por cada perfil con credenciales guardadas y sin código (si el perfil pide código, el launcher no lo pide: se conecta desde la ventana compacta), «Desconectar VPN», «Abrir Hangar» y «Salir».
5. **Atajo configurable:** una migración nueva crea `settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)`, con la clave `launcher.shortcut`. Dos comandos: `settings_shortcut` lo lee, y `settings_set_shortcut` valida el texto con el parser del plugin (con al menos un modificador y sin teclas multimedia), registra el nuevo, lo guarda y solo entonces suelta el anterior. Si algo falla, el anterior sigue activo. El campo para cambiarlo va en la ventana principal.
6. **Capability propia** `launcher.json`, con solo `core:default`, separada de `default.json`.
7. **Medición:** Rust registra en el log el tiempo entre el atajo y el `Focused(true)` del launcher. La validación toma la mediana de 20 aperturas con `pnpm tauri build`.

## Alternativas descartadas
- **`RegisterEventHotKey` directo con objc2:** es lo mismo que hace el plugin, pero con código `unsafe` propio y la gestión del ciclo de vida a mano.
- **Monitor global de teclado (`NSEvent` / `CGEventTap`):** pide permiso de Accesibilidad o de monitorización de entrada.
- **Crear la ventana en cada atajo:** cargar el webview cuesta cientos de ms y no cabe en el presupuesto.
- **Búsqueda en Rust o con un índice:** innecesaria para decenas de elementos; se reconsidera si la búsqueda llega a cubrir el historial.
- **Ajustes en un archivo JSON:** la spec ya los pone en SQLite y ese mecanismo ya existe.

## Criterios de aceptación
- `⌘⇧K` muestra el launcher con el cursor en el campo de búsqueda, desde cualquier app y en cualquier pantalla. Esc o un clic fuera lo ocultan.
- Con la app compilada en release, la mediana de apertura es menor de 150 ms según el log.
- Escribir parte del nombre de un servidor, de un repo o de una acción lo encuentra, y Enter lo ejecuta. Las flechas mueven la selección.
- Cambiar el atajo en la ventana principal funciona sin reiniciar. Un atajo inválido, sin modificador o que el sistema rechaza da error y el anterior sigue funcionando. El atajo se conserva tras reiniciar.
- Si el registro de `⌘⇧K` falla al arrancar, la app arranca igual y lo avisa.

## Consecuencias
- Hay una dependencia nueva (`tauri-plugin-global-shortcut`), una migración nueva y una capability nueva: requiere revisión humana.
- `settings` queda como el sitio para las próximas preferencias (rutas de binarios, idioma).
- ponytail: sin historial ni resultados recientes en el launcher; se añaden si la lista se queda corta en el uso diario.

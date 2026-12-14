# ADR-013: Barra de menú, ventana compacta e instancia única

**Estado:** Aceptado (Fase 6, 2026-12-14).

## Contexto
La Fase 6 pide un icono en la barra de menú desde el que se pueda conectar la VPN y abrir una sesión SSH sin abrir el dashboard (spec 13 y 14). Cerrar la ventana principal no debe cortar sesiones ni transferencias (spec 14, «Estabilidad»). La app tampoco debe arrancar dos veces, porque dos instancias se pelearían por la VPN, el ProcessManager y SQLite.

## Decisión
1. **Icono de bandeja** (`tauri` con la feature `tray-icon`), sin menú nativo. Un clic izquierdo muestra u oculta la **ventana compacta**.
2. La **ventana compacta** (`compact`) se declara en `tauri.conf.json` oculta y sin bordes, y queda precalentada. Es un webview con React: estado y conexión de la VPN, lista de servidores (primero los favoritos), «Abrir Hangar» y «Salir». Se coloca bajo el icono y se oculta al perder el foco. Al ser React, los textos pasan por `t` y se respeta el ADR-012.
3. **Ventana de terminal propia** (`term-N`): al elegir un servidor en la ventana compacta, Rust crea una ventana que abre `ssh` con `terminal_open_ssh`. La sesión queda ligada a esa ventana y se cierra cuando la ventana se destruye.
4. **Política Regular**: el icono sigue en el Dock. Cerrar la ventana principal solo la oculta; un clic en el Dock la vuelve a mostrar. La app termina con ⌘Q o con «Salir» y así sigue el mismo camino de salida que ya cierra los túneles, las transferencias, los procesos y la VPN.
5. **Instancia única** con `tauri-plugin-single-instance` (2.5.5): un segundo lanzamiento muestra la ventana principal de la instancia viva.
6. Todo el frontend usa el mismo `index.html` y elige la vista según la etiqueta de la ventana. Mostrar, ocultar y crear ventanas lo hacen comandos Rust (`window_show_main`, `app_quit`, `terminal_window_open`), así que las capabilities de las ventanas nuevas siguen en `core:default`.

## Alternativas descartadas
- **Menú nativo (NSMenu):** Rust tendría que escribir los textos (contra el ADR-012) y reconstruir el menú en cada cambio de estado.
- **Solo barra de menú (política Accessory):** la app desaparece del Dock y de ⌘Tab, y el uso principal sigue siendo la ventana grande.
- **Abrir la sesión en la ventana principal:** incumple la puerta de la fase («sin abrir el dashboard»).
- **`tauri-plugin-positioner`:** el evento de clic ya trae el rectángulo del icono y bastan unas pocas líneas para colocar la ventana.

## Criterios de aceptación
- El icono aparece en la barra de menú; un clic muestra u oculta la ventana compacta, que se oculta al perder el foco.
- Desde la ventana compacta se conecta y desconecta la VPN con credenciales guardadas (y OTP, si lo pide), sin abrir la ventana principal.
- Al elegir un servidor se abre una ventana de terminal con ssh; al cerrarla, `pgrep ssh` ya no encuentra esa sesión.
- Cerrar la ventana principal no corta las sesiones; el Dock la vuelve a mostrar; ⌘Q y «Salir» cierran todo igual que antes.
- Un segundo `open -n` de la app no crea otra instancia.

## Consecuencias
- Hay una dependencia nueva (`tauri-plugin-single-instance`) y una feature nueva de `tauri`. Requiere revisión humana porque cambia ventanas y procesos.
- Al mostrarse, la ventana compacta a veces no recibía el foco (y entonces no se ocultaba) en monitores secundarios. Se reintenta `set_focus` cada 15 ms (hasta 20 veces) y queda registrado en el log. El launcher confirmó la causa: con otra app al frente, el primer intento casi siempre falla porque la app aún no está activa; si vuelve a fallar, la ventana pasa a ser un `NSPanel` no activante.
- ponytail: el icono de la bandeja es el de la app y no un *template* monocromo. Se cambia cuando haya arte propio.

# Validación de la Fase 6

## Repositorios (ADR-011)

Automatizada: `cd src-tauri && cargo test --lib repos::` (incluye git real contra un
remoto `file://`: push, fetch, pull `--ff-only` y divergencia).

Manual con `pnpm tauri dev`, un repo de prueba con remote real y dos clones (`a` en
Hangar, `b` como "otra persona"):

1. Registro: una subcarpeta registra la raíz; duplicado, ruta relativa y carpeta sin
   repo dan error.
2. Escaneo de `~/Documents/apps`: excluye lo ya registrado, `node_modules` y ocultas.
3. Estado: un cambio y un archivo nuevo muestran `✎1 +1` y el upstream.
4. Fetch (`↓1`) y pull tras un push desde `b`.
5. Push de un commit local (`↑1` → limpio).
6. Divergencia: pull falla sin crear merge; push rechazado (sin `--force`).
7. Host key desconocida: falla con mensaje, sin colgarse; `pgrep -fl "git|ssh"` vacío.
8. Token falso en la URL: el error muestra `***` y no aparece en
   `~/Library/Logs/dev.hangar.app`.
9. VS Code y terminal en la carpeta del repo (`pwd`).
10. Quitar de la lista no toca la carpeta; los repos persisten tras reiniciar; al
    salir no queda ningún git.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | Recorrido completo. El escaneo necesitó aceptar `~` (6011ac3). |

## Barra de menú (ADR-013)

Recorrido manual con `pnpm tauri dev`, con el monitor de la Mac y dos externos:

1. El icono abre y oculta la ventana compacta; un clic fuera la oculta, en las tres pantallas.
2. Conectar y desconectar la VPN desde la ventana compacta, con credenciales guardadas y código.
3. Un servidor se abre en su propia ventana con ssh, sin la ventana principal.
4. Al cerrar esa ventana, `pgrep -fl ssh` ya no muestra su sesión (el túnel sigue, como debe).
5. Cerrar la ventana principal no corta `top`; el Dock la vuelve a mostrar; ⌘Q y «Salir» no dejan ningún ssh.
6. Lanzar el binario por segunda vez solo muestra la ventana de la instancia viva.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | En monitores secundarios la ventana a veces no tomaba el foco y no se ocultaba; ahora se reintenta (37cbec0). |

## Launcher (ADR-014)

Recorrido manual con `pnpm tauri dev`:

1. ⌘⇧K abre el launcher con el cursor en la búsqueda, en la pantalla del ratón y desde cualquier app. Esc, un clic fuera o el atajo otra vez lo ocultan.
2. Un servidor se abre en su ventana de terminal; un repo, en VS Code; las acciones de VPN, Abrir Hangar y Salir funcionan. La búsqueda ignora mayúsculas y acentos.
3. Cambiar el atajo a `Alt+Space` funciona sin reiniciar. `K` sola da error y el anterior sigue activo. El atajo se conserva tras reiniciar.

Tiempo entre el atajo y el foco (log `launcher abierto`):

| Fecha | Mediana | Peor | Notas |
|-------|---------|------|-------|
| 2026-12-14 | ~137 ms | 145 ms | Reintento de foco cada 120 ms: casi siempre hacía falta. |
| 2026-12-14 | ~7 ms | 57 ms | Reintento cada 15 ms. |
| 2026-12-23 | 9 ms | 10 ms | Con `pnpm tauri build`, 20 aperturas. Las anteriores, en dev. |

Puerta cumplida: por debajo de los 150 ms de la spec.

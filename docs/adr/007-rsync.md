# ADR-007: rsync de Homebrew obligatorio

**Estado:** Propuesto (Fase 4, 2026-12-11).

## Contexto
R3: el `/usr/bin/rsync` de macOS no es rsync 3.x. En macOS 26.7 es `openrsync` ("protocol version 29, rsync version 2.6.9 compatible"). No admite `--info=progress2`, que da una sola línea de progreso global (bytes, %, velocidad, ETA) en vez de una por archivo. Homebrew instala rsync 3.x (3.5.2 en el equipo de desarrollo). El BinaryResolver ya busca en `/opt/homebrew/bin` antes que en `/usr/bin`.

## Decisión
- Se exige rsync **≥ 3.1** (la versión que introdujo `--info=progress2`). Se comprueba la primera línea de `rsync --version` (`rsync  version X.Y.Z ...`). Si el binario resuelto es más antiguo u `openrsync`, la transferencia no arranca y se muestra "Instala rsync 3 con `brew install rsync`".
- Argumentos fijos: `-a --partial -s --info=progress2 --no-inc-recursive --outbuf=L`.
  - `-s` (`--protect-args`): la ruta remota viaja por el protocolo y la shell remota no la interpreta.
  - `--no-inc-recursive`: el total se conoce desde el principio y el % no retrocede. A cambio, la lista de archivos se construye entera antes de empezar.
  - `--outbuf=L`: el progreso llega por la tubería sin esperar a que se llene el búfer.
  - Sin `--delete`: una transferencia nunca borra en el destino.
- Transporte: `-e` con el `ssh` resuelto, `BatchMode=yes`, `ServerAlive` 15 s × 3 y `ControlMaster=no` con el `ControlPath` de la terminal. Si hay una pestaña abierta al servidor, rsync usa su conexión y no repite la autenticación (R4, útil con 2FA). Si no la hay, conecta solo, sin crear un maestro. `StrictHostKeyChecking` no se toca.
- rsync divide la cadena de `-e` por espacios y respeta las comillas simples. Cada elemento va entre comillas simples y se rechaza cualquier valor que contenga `'` (por ejemplo, una ruta de llave). No interviene ninguna shell local.
- La ruta local debe ser absoluta. Así rsync no puede confundirla con `host:ruta`.
- El progreso se lee de stdout separando por `\r` y `\n`. Los bytes se leen ignorando los separadores de miles, porque dependen del locale.

## Alternativas descartadas
- **Compatibilidad con `openrsync`:** sin progreso global, solo `--progress` por archivo, y su comportamiento cambia entre versiones de macOS. Habría que mantener dos parsers.
- **Incluir rsync en la app:** obliga a firmarlo y a mantenerlo actualizado (GPL-3; habría que distribuir el código fuente). Para una app personal, `brew install rsync` es más simple.

## Consecuencias
- Una dependencia más de Homebrew, como `openvpn` (ADR-001). La pantalla de diagnóstico ya muestra qué binario y versión se usan.
- Con `--partial`, un archivo cancelado a medias queda en el destino y la siguiente ejecución lo continúa. La reanudación explícita sigue fuera del MVP (7.5).

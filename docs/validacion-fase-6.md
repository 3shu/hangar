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

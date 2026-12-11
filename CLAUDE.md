# Hangar

App personal de macOS (Apple Silicon, macOS 13+) que integra VPN (OpenVPN), servidores SSH, terminales, túneles, transferencias rsync y repos Git sobre un único motor Rust. Local-first, sin backend.
Fuente de verdad del diseño: `hangar-spec-v2.md`. Decisiones: `docs/adr/`. Fase actual: ver el roadmap (sección 13 de la spec).

## Stack
Tauri 2 · React + TypeScript (Vite, pnpm) · Rust + Tokio · tauri-specta (tipos Rust→TS) · SQLite (rusqlite, desde la Fase 3) · Keychain · OpenSSH/rsync/git/openvpn del sistema.

## Estructura
- `src/`: frontend. `src/bindings/` se **genera** desde Rust; no se edita a mano (`pnpm bindings`).
- `src-tauri/src/core/`: error común, logging y, más adelante, ProcessManager y BinaryResolver.
- `src-tauri/src/features/<feature>/`: vertical slices (modelo, servicio, adaptador, comandos). Se crean cuando la fase los necesita.
- Un solo crate. Traits solo con 2+ implementaciones reales o para sustituir la ejecución de procesos en pruebas.

## Verificación (obligatoria antes de cada commit)
```sh
pnpm typecheck && pnpm test && pnpm build
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
git diff --exit-code src/bindings   # si cambió, commitear los bindings regenerados
```
Setup inicial: `pnpm install && pnpm run prepare` (activa `.githooks/pre-commit`). Ejecutar la app: `pnpm tauri dev`.

## Reglas de código
- Errores: `thiserror` en los módulos; `AppError` (serializable y con specta) hacia el frontend. `anyhow` solo en los bordes.
- Sin `unwrap()` fuera de pruebas y sin `println!`/`eprintln!` (clippy lo impone). Logs con `tracing`.
- Comandos Tauri nuevos: `#[tauri::command]` + añadirlos a `collect_commands!` en `lib.rs`. Validar todos los argumentos.
- Capabilities mínimas por ventana. CSP estricta; nada de contenido remoto en el webview.
- No inventar APIs: ante la duda sobre un crate o una API de Tauri, leer la documentación o el código fuente en `~/.cargo/registry`. Fijar versiones exactas de dependencias en RC.
- Proponer un ADR (`docs/adr/NNN-titulo.md`) antes de cualquier decisión de arquitectura.

## Seguridad (no negociable, sección 8 de la spec)
- Procesos con `Command::arg`, nunca shell ni concatenación de strings.
- Ningún secreto en texto plano, en SQLite ni en logs. Los secretos van a Keychain.
- **Nunca leer, imprimir ni registrar el contenido de llaves `.pem`, perfiles `.ovpn` ni credenciales.** Las pruebas usan fixtures generados (`ssh-keygen`), nunca archivos reales.
- No desactivar `StrictHostKeyChecking`. No modificar `~/.ssh/config` sin una acción explícita del usuario. Nunca borrar archivos originales del usuario.
- La app no corre como root; la elevación se limita al helper de VPN (ADR-001).
- Los cambios en procesos, privilegios, Keychain, capabilities o manejo de llaves requieren revisión humana: señálalos explícitamente.

## Flujo
Una tarea pequeña por sesión, con el criterio de aceptación escrito antes. Pruebas primero en ProcessManager, el parser de `.ovpn` y la redacción de logs. Commits pequeños en ramas `phase-N` o `feat/...`, con PR hacia `main`.

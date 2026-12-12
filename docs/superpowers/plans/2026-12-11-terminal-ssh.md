# Terminal SSH Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Abrir desde el panel de servidores una pestaña de terminal con `ssh` al servidor, con ControlMaster sin persistencia y `ServerAliveInterval`.

**Architecture:** Funciones puras en `terminal/ssh.rs` construyen los argumentos y la carpeta del ControlPath. Un comando `terminal_open_ssh` en `servers/mod.rs` (donde vive `target_and_key`) arma el `CommandBuilder` con el mismo entorno PTY que la shell local y lo abre con `Terminals::open`. El panel pide la pestaña al workspace con un evento del DOM.

**Tech Stack:** Rust, portable-pty, tauri-specta, React/TS, xterm.js.

**Spec:** `docs/superpowers/specs/2026-12-11-terminal-ssh-design.md`

## Global Constraints
- Procesos con `Command::arg`/`CommandBuilder::arg`, nunca shell.
- No `BatchMode`, no tocar `StrictHostKeyChecking`, no agent forwarding.
- Opciones exactas: `ControlMaster=auto`, `ControlPath=<dir>/%C`, `ServerAliveInterval=15`, `ServerAliveCountMax=3`. Sin `ControlPersist`.
- Límite del socket: `len(dir) + 1 + 40 + 17 <= 104` bytes; si no, sin opciones de ControlMaster y `tracing::warn!`.
- Logs solo con ids; nunca rutas de llaves.
- Verificación de CLAUDE.md antes de cada commit; commits con `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus
1. Carpeta `hcm` ya existente con permisos amplios o de otro dueño (p. ej. `/tmp` sin `TMPDIR`): se aprieta a 0700 si es nuestra; si no, sin ControlMaster. → pruebas en Task 1.
2. `TMPDIR` largo: sin ControlMaster, la sesión abre igual. → prueba en Task 1.
3. Servidor con llave: `-i` va antes del `--` y del destino, las opciones `-o` también. → prueba en Task 1.
4. Servidor inexistente o llave borrada: error claro, sin pestaña colgada. → cubierto por `target_and_key` (errores existentes); el frontend muestra el error del workspace.
5. Cerrar la pestaña maestra con otra pestaña del mismo host abierta: la otra pierde la conexión (decisión A aceptada). Sin prueba; documentado.

---

### Task 1: Argumentos y carpeta del ControlPath

**Files:**
- Create: `src-tauri/src/features/terminal/ssh.rs`
- Modify: `src-tauri/src/features/terminal/mod.rs` (`pub mod ssh;`)

**Interfaces:**
- Consumes: `servers::ssh_config::target_args(&Target, Option<&str>) -> Vec<String>`, `servers::store::Target`.
- Produces:
  - `pub fn ssh_args(t: &Target, key: Option<&str>, control: Option<&Path>) -> Vec<String>`
  - `pub fn control_dir(tmp: &Path) -> Option<PathBuf>` — crea `tmp/hcm` 0700 (o lo aprieta si es nuestro), comprueba el límite de longitud; `None` si no cabe, no es directorio o el dueño no es el usuario (`MetadataExt::uid` vs `libc::getuid`).

- [ ] **Step 1: Tests**
  - `args_con_control`: con `control=Some("/t/hcm")` y alias `web`, el resultado empieza por `["-o","ControlMaster=auto","-o","ControlPath=/t/hcm/%C","-o","ServerAliveInterval=15","-o","ServerAliveCountMax=3"]` y termina por `["--","web"]`.
  - `args_sin_control`: con `None`, no contiene ningún `Control*`, sí `ServerAliveInterval=15`.
  - `args_con_llave`: host/puerto/usuario + llave `/k`: contiene `-i /k` y `IdentitiesOnly=yes` antes de `--`.
  - `control_dir_crea_0700`: tempdir → `Some(tmp/hcm)`, modo `0o700`.
  - `control_dir_aprieta_existente`: `tmp/hcm` creado 0755 → `Some`, modo 0700.
  - `control_dir_ruta_larga`: tmp con un componente de 80 caracteres → `None`.
  - `control_dir_no_es_directorio`: `tmp/hcm` es archivo → `None`.
- [ ] **Step 2:** `cargo test --lib terminal::ssh` → FAIL (no compila).
- [ ] **Step 3:** Implementar. `SOCKET_MAX = 104`, `HASH = 40`, `TEMP_SUFFIX = 17`.
- [ ] **Step 4:** `cargo test --lib terminal::ssh` → PASS.
- [ ] **Step 5:** Verificación completa y commit `feat(terminal): argumentos ssh con ControlMaster y ServerAlive`.

### Task 2: Comando `terminal_open_ssh`

**Files:**
- Modify: `src-tauri/src/features/terminal/mod.rs` — extraer `pub fn pty_command(program: impl AsRef<OsStr>) -> CommandBuilder` (entorno de `pty_env`), y `pub fn size` → `pub(crate)`; añadir `pub fn notify_exit(app: &AppHandle) -> impl FnOnce(u32)`.
- Modify: `src-tauri/src/features/servers/mod.rs` — comando.
- Modify: `src-tauri/src/lib.rs` — registrar; `src/bindings/index.ts` regenerado.
- Test: `#[ignore] terminal_ssh_contenedor` en `terminal/ssh.rs`.

**Interfaces:**
- Consumes: Task 1; `target_and_key(&Db, u32)`; `Terminals::open`.
- Produces: `#[tauri::command] terminal_open_ssh(app, pm, terms, db, id: u32, cols: u16, rows: u16, output: Sink) -> AppResult<u32>`; TS `commands.terminalOpenSsh(id, cols, rows, channel)`.

- [ ] **Step 1: Test `#[ignore]`** (reutiliza la imagen `hangar-sshd-test` del Dockerfile de fixtures; extraer el arranque del contenedor de `reach.rs` a un helper `#[cfg(test)] pub(crate)` si hace falta): abre `ssh` con `ssh_args` (alias no; host `127.0.0.1`, puerto del contenedor, usuario `hangar`) más `-F <vacío> -o UserKnownHostsFile=<tmp>` en un PTY de `portable_pty`; lee hasta ver `"authenticity of host"` antes de 10 s; responde `yes\n` y espera ver `"Permanently added"`. Luego verifica que existe un socket en la carpeta de control.
- [ ] **Step 2:** `cargo test --lib terminal_ssh_contenedor -- --ignored` → falla antes de existir el código (no compila) y pasa tras Step 3.
- [ ] **Step 3:** Implementar el comando: `size(cols, rows)?`, `target_and_key` (suelta el lock), `resolve("ssh")` o `SshConfigError::NoBinary`, `control_dir(&std::env::temp_dir())` (si `None`, `warn!` con id), `pty_command(ssh)` + `args`, `terms.open(..., notify_exit(&app))`. `terminal_open` pasa a usar `pty_command(login_shell)` + `-l`. `info!(id, "terminal ssh")`.
- [ ] **Step 4:** Verificación completa (bindings regenerados) y commit `feat(terminal): sesión ssh en el PTY`.

### Task 3: Frontend

**Files:**
- Modify: `src/features/terminal/session.ts` — `static openSsh(host, serverId)`; refactor compartido con `open`.
- Modify: `src/features/terminal/Workspace.tsx` — escucha `window` `"hangar:open-ssh"` con `detail: {id, name}`; la pestaña muestra `name` si lo tiene.
- Modify: `src/features/servers/ServerPanel.tsx` — botón "Abrir terminal" en un servidor guardado; con `reach === "hostKeyUnknown"`, botón dentro del resultado con clase `primary` y texto `t.serverOpenTerminalHostKey`.
- Create: `src/features/terminal/openSsh.ts` — `export const OPEN_SSH = "hangar:open-ssh"; export function requestSsh(id: number, name: string): void`.
- Modify: `src/i18n/es.ts`, `en.ts`: `serverOpenTerminal` ("Abrir terminal" / "Open terminal"), `serverOpenTerminalHostKey` ("Abrir terminal para aceptar la huella" / "Open a terminal to accept the fingerprint").

- [ ] **Step 1:** Implementar (sin harness de componentes; la lógica es pegamento).
- [ ] **Step 2:** `pnpm typecheck && pnpm test && pnpm build` → PASS.
- [ ] **Step 3:** Verificación completa y commit `feat(servers): abrir terminal ssh desde el panel`; marcar en `hangar-spec-v2.md` §13 "Terminal SSH sobre el PTY…" y "Flujo de primera conexión…".

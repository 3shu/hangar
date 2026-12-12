# Conectividad y política de VPN Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** VPN requerida por servidor y comprobación SSH real no interactiva con diagnóstico.

**Architecture:** columna `servers.vpn_profile`; `features/servers/reach.rs` construye y ejecuta `ssh BatchMode` y clasifica stderr; política de VPN como función pura en el frontend.

**Tech Stack:** Rust std (Command, try_wait), Tauri async + spawn_blocking, React/TS, Docker para el fixture `sshd`.

**Spec:** `docs/superpowers/specs/2026-12-11-conectividad-y-vpn-design.md`

## Global Constraints
- `Command::arg`, destino tras `--`; nunca `StrictHostKeyChecking=no` ni `UserKnownHostsFile=/dev/null` en código de producción.
- stdin `null`; stdout descartado; stderr solo se clasifica y se muestra su primera línea útil.
- Plazo total 20 s; `ConnectTimeout=5`.
- Fixtures: llaves generadas con `ssh-keygen` en temp; `-F <config vacía>` y `UserKnownHostsFile` temporal en pruebas, nunca los del usuario.

## Review Focus
- Host key cambiada (`REMOTE HOST IDENTIFICATION HAS CHANGED`) → `hostKeyChanged`, no `other`; prueba de clasificación en Task 2.
- Llave con passphrase sin agente → `authFailed` (BatchMode no pregunta); cubierto por "Permission denied" en Task 2.
- `ProxyCommand`/`Match exec` que cuelga → se mata a los 20 s y devuelve `timeout`; prueba con un `ProxyCommand` `sleep` en Task 2.
- Perfil VPN borrado tras asignarlo → la UI dice "perfil inexistente" y la política lo trata como requisito no cumplido; prueba en Task 3 (`vpnPolicy`).
- Cambiar de VPN cuando la nueva pide OTP → error visible, la VPN anterior queda desconectada (lo eligió el usuario); manual.

---

### Task 1: Migración 3 y `vpn_profile`

**Files:** `src-tauri/src/core/db.rs`, `src-tauri/src/features/servers/store.rs`, `src-tauri/src/features/servers/mod.rs`.

**Produces:** `ServerInput.vpn_profile: Option<String>`.

- [ ] Prueba (RED): `store::tests::crud_completo` conserva `vpn_profile: Some("corp-123")`; `validacion` rechaza `vpn_profile` `""`, `"../x"`, `"a b"`; acepta `"corp-1700000000000"`.
- [ ] Migración 3: `ALTER TABLE servers ADD COLUMN vpn_profile TEXT;`. Validación: 1-128 caracteres `[A-Za-z0-9_-]` (el formato de `vpn::import::dir_name`).
- [ ] `server_create`/`server_update` reciben `State<Vpn>` y, si hay perfil, comprueban que esté en `vpn.profiles()` → si no, `InvalidArgument("el perfil VPN no existe")`.
- [ ] `cargo test --lib` verde; commit `feat(servers): VPN requerida por servidor`.

### Task 2: Comprobación SSH real

**Files:** Create `src-tauri/src/features/servers/reach.rs`; Create `src-tauri/tests-fixtures/sshd/Dockerfile`; modify `ssh_config.rs`, `mod.rs`, `lib.rs`.

**Produces:**
- `ssh_config::target_args(t: &Target, key: Option<&str>) -> Vec<String>` (lo de `args` sin `-G`; `args` = `-G` + esto).
- `reach::check_args(t, key) -> Vec<String>` = `["-o","BatchMode=yes","-o","ConnectTimeout=5"] + target_args + ["exit"]`.
- `pub enum Reach { Ok, HostKeyUnknown, HostKeyChanged, AuthFailed, Timeout, Refused, Unresolved, Other }` (camelCase, specta).
- `pub struct ReachResult { reach: Reach, detail: Option<String>, elapsed_ms: u32 }`.
- `reach::run(cmd: &mut Command, limit: Duration) -> io::Result<ReachResult>`; `reach::classify(code_ok: bool, stderr: &str) -> Reach`.
- Comando `async server_check(id) -> ReachResult` (spawn_blocking).

- [ ] Pruebas (RED):
  - `classify_mensajes`: `Could not resolve hostname`→Unresolved; `Connection refused`→Refused; `Operation timed out`/`Connection timed out`→Timeout; `Host key verification failed.`→HostKeyUnknown; `WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!`→HostKeyChanged; `Permission denied (publickey).`→AuthFailed; otro→Other; éxito→Ok.
  - `check_args_con_llave`: `["-o","BatchMode=yes","-o","ConnectTimeout=5","-i","/k","-o","IdentitiesOnly=yes","-p","2222","-l","u","--","h","exit"]`.
  - `real_rechazada_y_no_resuelta` (sin Docker): `127.0.0.1` puerto 1 → Refused; `nope.invalid` → Unresolved.
  - `plazo_total`: `-o ProxyCommand="sleep 30"` con límite 1 s → Timeout y vuelve en < 3 s.
  - `#[ignore] contenedor_sshd`: construye `tests-fixtures/sshd`, lo arranca en `127.0.0.1:<puerto libre>` con la llave pública generada; known_hosts vacío → HostKeyUnknown; tras `ssh-keyscan` → Ok con la llave buena; otra llave → AuthFailed; al final `docker rm -f`.
- [ ] Implementar. `run`: spawn con stdin/stdout null y stderr piped; `try_wait` cada 50 ms hasta `limit`, luego `kill` → Timeout. `detail` = primera línea de stderr que no empiece por `@` ni `Warning: Permanently added`.
- [ ] `cargo test --lib` y `cargo test --lib -- --ignored contenedor_sshd` verdes; commit `feat(servers): comprobación de conectividad con ssh BatchMode`.

### Task 3: UI: selector de VPN, comprobación y política

**Files:** `src/features/servers/form.ts`, `form.test.ts`, `ServerPanel.tsx`, create `src/features/vpn/policy.ts` + `policy.test.ts`, `src/i18n/{es,en}.ts`.

**Produces:** `vpnPolicy(required: string | null, status: VpnStatus, profiles: string[]): { kind: "none" } | { kind: "ok" } | { kind: "missing"; required } | { kind: "switch"; required; active: string | null }`.

- [ ] Pruebas (RED): form `vpnProfile` ida y vuelta (`""` ↔ null); `vpnPolicy`: sin requisito→none; requerido conectado→ok; requerido conectando→switch (active = perfil); otro conectado→switch con active; desconectado→switch active null; perfil no listado→missing.
- [ ] Implementar: selector "VPN requerida" con `vpnProfiles()`; en un servidor guardado, aviso de política + botón "Cambiar a X" (desconecta si hay otra, espera `vpnStatus` `disconnected` máx. 15 s, `vpnConnect(X, null, null, null, false)`; error → aviso con texto del error y "usa la barra de VPN"); botón "Comprobar" → `serverCheck`, muestra resultado traducido + detalle + ms; con `hostKeyUnknown` el texto dice que la primera conexión se hace en una terminal (el botón llega con la terminal SSH).
- [ ] Verificación completa; commit `feat(servers): comprobación y política de VPN en el panel`; marcar el roadmap.

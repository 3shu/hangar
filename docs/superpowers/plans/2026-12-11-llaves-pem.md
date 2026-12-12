# Registro de llaves `.pem` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** inventario de llaves privadas (referencia o importación) asociables a servidores y usadas con `-i <ruta> -o IdentitiesOnly=yes`.

**Architecture:** tabla `keys` (migración 2) y `servers.key_id`. `features/servers/keys.rs` concentra el SQL y las operaciones de archivo de las llaves. Formato y passphrase se comprueban con `ssh-keygen -y -P "" -f`; la app no abre la llave.

**Tech Stack:** Rust (rusqlite, std::fs, std::process::Command), React/TS, tauri-specta.

**Spec:** `docs/superpowers/specs/2026-12-11-llaves-pem-design.md` y `hangar-spec-v2.md` §7.6.

## Global Constraints
- Nunca leer, registrar ni guardar el contenido de una llave (en `ssh-keygen -y`, stdout → `Stdio::null()`).
- Nunca borrar un original; solo la copia importada en `<app_data>/keys/`.
- Directorio de copias 0700, archivo 0600. Permisos aceptados: 0600 y 0400.
- Procesos con `Command::arg`; `--` no es aceptado por `ssh-keygen`, así que la ruta debe ser absoluta (no empieza por `-`).
- Pruebas solo con fixtures de `ssh-keygen -q -t ed25519 -N <pass> -f <tmp>`; se saltan si no hay `ssh-keygen`.
- Verificación del CLAUDE.md antes de cada commit; bindings regenerados.

## Review Focus
- Registrar dos veces la misma ruta → error "la llave ya está registrada" (UNIQUE(path)); prueba en Task 1.
- Borrar una llave usada por un servidor → error claro, no FK cruda; prueba en Task 1.
- Llave importada cuyo archivo de copia ya no existe → `key_delete` no falla; prueba en Task 2.
- Ruta a un directorio, a un `.pub` o a un archivo de texto → `Invalid`/"no es una llave privada"; prueba en Task 2.
- Destino `Host` sin usuario con llave → `Invalid("el usuario es obligatorio con una llave")`; prueba en Task 1.

---

### Task 1: Migración 2 y SQL de llaves

**Files:**
- Modify: `src-tauri/src/core/db.rs` (añadir migración 2)
- Create: `src-tauri/src/features/servers/keys.rs` (modelo + SQL; las operaciones de archivo llegan en Task 2)
- Modify: `src-tauri/src/features/servers/store.rs` (`key_id`)

**Interfaces:**
- Produces:
  - `pub struct Key { id: u32, name: String, path: String, imported: bool }` (Serialize, specta, camelCase)
  - `keys::list(&Connection) -> Result<Vec<Key>, StoreError>`, `keys::get(&Connection, u32) -> Result<Key, StoreError>`
  - `keys::insert(&Connection, name: &str, path: &Path, imported: bool) -> Result<Key, StoreError>`
  - `keys::remove(&Connection, id: u32) -> Result<Key, StoreError>` (devuelve la fila borrada)
  - `ServerInput.key_id: Option<u32>`
  - `StoreError::DuplicateKey` ("la llave ya está registrada") y `StoreError::KeyInUse` ("la llave está asignada a un servidor")

- [ ] **Step 1: Migración 2 en `MIGRATIONS`**

```sql
CREATE TABLE keys (
    id       INTEGER PRIMARY KEY,
    name     TEXT NOT NULL UNIQUE,
    path     TEXT NOT NULL UNIQUE,
    imported INTEGER NOT NULL DEFAULT 0
) STRICT;
ALTER TABLE servers ADD COLUMN key_id INTEGER REFERENCES keys(id) ON DELETE RESTRICT;
```

- [ ] **Step 2: Pruebas que fallan en `keys.rs` y `store.rs`**
  - `keys::tests::crud_y_unicidad`: insert → list → get; misma ruta otra vez → `DuplicateKey`; mismo nombre → `DuplicateKey`.
  - `keys::tests::borrar_llave_en_uso`: servidor con `key_id` → `remove` da `KeyInUse`; tras quitar `key_id` del servidor, `remove` devuelve la `Key`.
  - `store::tests::validacion`: añadir a `bad` `host("x","h",None,None)` con `key_id: Some(1)` (sin usuario), y a `good` un alias con `key_id: Some(1)`.
  - `store::tests::crud_completo`: el round-trip conserva `key_id`.

- [ ] **Step 3: Implementar.** `key_id` en `COLS`, `from_row`, INSERT/UPDATE; `validate` exige usuario si `Target::Host` y `key_id.is_some()`. `KeyInUse` se mapea desde `SQLITE_CONSTRAINT_FOREIGNKEY` en `remove`; `key_id` inexistente al crear servidor → `Invalid("la llave no existe")` (mismo código FK). Ajustar los helpers de prueba existentes (`key_id: None`).

- [ ] **Step 4:** `cd src-tauri && cargo test servers` → PASS. Commit `feat(servers): tabla de llaves y key_id en servidores`.

### Task 2: Operaciones de archivo de llaves

**Files:** Modify `src-tauri/src/features/servers/keys.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `#[derive(Serialize, specta::Type)] pub struct KeyCheck { mode: u32, perms_ok: bool, status: KeyStatus, synced_folder: bool }`
  - `pub enum KeyStatus { Ok, Passphrase, NotAKey, Missing, Unchecked }` (camelCase)
  - `keys::check(keygen: &Path, path: &Path) -> KeyCheck`
  - `keys::fix_perms(path: &Path) -> io::Result<()>` (chmod 0600)
  - `keys::copy_private(src: &Path, root: &Path) -> io::Result<PathBuf>` (crea `root` 0700; destino `root/<stem saneado>-<ms>` con `create_new` 0600; en error borra solo el destino parcial)
  - `keys::delete_copy(path: &Path, root: &Path) -> io::Result<()>` (solo si `path.starts_with(root)`; `NotFound` se ignora)

- [ ] **Step 1: Pruebas que fallan** (fixture en `temp_dir`, salto si no hay `ssh-keygen`):
  - `check_llave_sin_passphrase`: 0600 → `{perms_ok: true, status: Ok}`; tras chmod 0644 → `perms_ok: false`, `mode == 0o644`; `fix_perms` → 0600.
  - `check_passphrase_y_no_llave`: `-N secreto` → `Passphrase`; archivo de texto 0600 → `NotAKey`; `.pub` (chmod 0600) → `NotAKey`; directorio → `NotAKey`; ruta inexistente → `Missing`.
  - `carpeta_sincronizada`: `synced_folder(Path)` true para `~/Library/Mobile Documents/x`, `~/Library/CloudStorage/x`, `~/Dropbox/x`; false para `~/.ssh/x`.
  - `copia_privada`: `copy_private` → archivo 0600 en `root` 0700, el original sigue y sin cambios de modo; `delete_copy` lo borra; segunda llamada OK; `delete_copy` fuera de `root` → error y el archivo sigue.

- [ ] **Step 2: Implementar.** `check`: `symlink_metadata` inexistente → `Missing`; no regular → `NotAKey`; permisos distintos de 0600/0400 → `Unchecked` (ssh-keygen fallaría con "bad permissions"); si no, `ssh-keygen -y -P "" -f <path>` con stdin/stdout `null` y stderr capturado: éxito → `Ok`; stderr con `incorrect passphrase` → `Passphrase`; otro fallo → `NotAKey`. Añadir a las pruebas: 0644 → `Unchecked`. `synced_folder` compara componentes de la ruta (`Mobile Documents`, `CloudStorage`, `Dropbox`). `copy_private` usa `io::copy` con `take(64 KiB + 1)` y rechaza si se supera.

- [ ] **Step 3:** `cargo test keys` → PASS. Commit `feat(servers): comprobación, corrección de permisos y copia de llaves`.

### Task 3: Comandos y `-i … IdentitiesOnly` en `ssh -G`

**Files:** Modify `src-tauri/src/features/servers/mod.rs`, `ssh_config.rs`, `src-tauri/src/lib.rs`; regenerar `src/bindings`.

**Interfaces:**
- Consumes: Tasks 1-2. Directorio de copias: `app_data_dir()/keys`, guardado en un `State<KeysRoot(PathBuf)>` gestionado en `setup`.
- Produces (comandos):
  - `key_list() -> Vec<Key>`
  - `key_check(id: u32) -> KeyCheck`
  - `key_register(path: String, name: String, import: bool, fix_perms: bool) -> Key`: ruta absoluta y archivo regular, nombre 1-64; en modo referencia, si `!perms_ok && !fix_perms` → `NeedsConfirmation("permisos 0644: OpenSSH exige 0600")` y con `fix_perms` → `chmod 0600` del original. En modo importación el original nunca se toca y la copia nace 0600. Después se ejecuta `check` sobre la ruta final. `NotAKey`/`Missing` → `InvalidArgument`. `Passphrase` se acepta.
  - `key_delete(id: u32)`: `remove` y, si `imported`, `delete_copy`. Si el SQL falla no se borra nada.
  - `ssh_config::args(t: &Target, key: Option<&str>)`: con llave añade `-i <ruta> -o IdentitiesOnly=yes` antes de `--`.

- [ ] **Step 1:** test `args_con_llave` en `ssh_config.rs`: `["-G","-i","/k/a.pem","-o","IdentitiesOnly=yes","--","web"]`. Falla.
- [ ] **Step 2:** implementar comandos, `tracing::info!(id, imported, "llave registrada")` (sin ruta en logs), añadir a `collect_commands!`, `server_effective_config` pasa la ruta de la llave.
- [ ] **Step 3:** verificación completa del CLAUDE.md; `git diff src/bindings` muestra los tipos nuevos. Commit `feat(servers): comandos de llaves e IdentitiesOnly`.

### Task 4: UI de llaves

**Files:** Create `src/features/servers/KeyPanel.tsx`; modify `ServerPanel.tsx`, `form.ts`, `form.test.ts`, `src/i18n/es.ts`, `src/i18n/en.ts`.

**Interfaces:** Consumes los comandos de Task 3.

- [ ] **Step 1:** `form.test.ts`: `toInput` con `keyId: "3"` → `key_id: 3`; con `""` → `null`; `fromServer` conserva `keyId`. Falla.
- [ ] **Step 2:** `Form.keyId: string` (select). `KeyPanel`: lista con nombre, "importada"/"referencia" y resultado de `keyCheck` (permisos, passphrase, aviso de carpeta sincronizada); alta con ruta (campo de texto, como la VPN, y soltar archivo) + nombre + casilla "Importar copia"; ante `NeedsConfirmation`, botón "Corregir permisos a 0600" que repite con `fixPerms: true`; borrar con confirmación y el texto "El archivo original no se borra" (si importada: "Se borra solo la copia de Hangar"). Selector "Llave" en el formulario del servidor.
- [ ] **Step 3:** verificación completa; prueba manual `pnpm tauri dev` con una fixture 0644. Commit `feat(servers): panel de llaves y selector en servidores`.
- [ ] **Step 4:** marcar la casilla del roadmap en `hangar-spec-v2.md` §13.

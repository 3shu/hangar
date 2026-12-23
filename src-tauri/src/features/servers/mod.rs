pub mod aliases;
pub mod keys;
pub mod reach;
pub mod ssh_config;
#[cfg(test)]
pub mod sshd_fixture;
pub mod store;

use std::path::{Path, PathBuf};

use tauri::{AppHandle, State};

use crate::core::process::ProcessManager;
use crate::features::terminal::{self, session::Sink, session::Terminals};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult, Msg};
use crate::features::activity::{self as act, Action, Entity, Module, Status};
use crate::features::repos::expand_home;
use crate::features::vpn::service::Vpn;
use keys::{Key, KeyCheck, KeyStatus};
use ssh_config::{EffectiveConfig, SshConfigError};
use store::{Server, ServerInput, StoreError, Target};

/// Directorio de las copias importadas de llaves (0700).
pub struct KeysRoot(pub PathBuf);

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> Self {
        AppError::InvalidArgument(match e {
            StoreError::Sqlite(e) => return AppError::internal(e),
            StoreError::Invalid(m) => m,
            StoreError::DuplicateName => Msg::DuplicateServer,
            StoreError::NotFound => Msg::NotFound,
            StoreError::DuplicateKey => Msg::DuplicateKey,
            StoreError::KeyInUse => Msg::KeyInUse,
            StoreError::DuplicateRepo => Msg::DuplicateRepo,
        })
    }
}

impl From<SshConfigError> for AppError {
    fn from(e: SshConfigError) -> Self {
        AppError::Internal(match e {
            SshConfigError::NoBinary => Msg::BinaryMissing { name: "ssh".into() },
            SshConfigError::Failed(text) => Msg::SshConfigFailed { text },
            e => return AppError::internal(e),
        })
    }
}

#[tauri::command]
pub fn server_list(db: State<'_, Db>) -> AppResult<Vec<Server>> {
    Ok(store::list(&db.conn())?)
}

/// El perfil VPN requerido debe existir al asignarlo; si se borra después, la UI
/// lo muestra como inexistente (no se cambia nada en silencio).
fn check_vpn(vpn: &Vpn, input: &ServerInput) -> AppResult<()> {
    match &input.vpn_profile {
        Some(p) if !vpn.profiles().contains(p) => Err(Msg::VpnProfileMissing.into()),
        _ => Ok(()),
    }
}

#[tauri::command]
pub fn server_create(
    db: State<'_, Db>,
    vpn: State<'_, Vpn>,
    input: ServerInput,
) -> AppResult<Server> {
    check_vpn(&vpn, &input)?;
    let s = store::create(&db.conn(), input)?;
    tracing::info!(id = s.id, "servidor creado");
    act::record(
        &db,
        Module::Server,
        Action::Created,
        Status::Ok,
        Some(Entity::Name(s.data.name.clone())),
        None,
    );
    Ok(s)
}

#[tauri::command]
pub fn server_update(
    db: State<'_, Db>,
    vpn: State<'_, Vpn>,
    id: u32,
    input: ServerInput,
) -> AppResult<Server> {
    check_vpn(&vpn, &input)?;
    Ok(store::update(&db.conn(), id, input)?)
}

/// Borra el servidor del inventario. Ningún archivo del usuario se toca.
#[tauri::command]
pub fn server_delete(db: State<'_, Db>, id: u32) -> AppResult<()> {
    let name = store::get(&db.conn(), id)?.data.name;
    store::delete(&db.conn(), id)?;
    tracing::info!(id, "servidor borrado");
    act::record(
        &db,
        Module::Server,
        Action::Deleted,
        Status::Info,
        Some(Entity::Name(name)),
        None,
    );
    Ok(())
}

/// Destino del servidor y ruta de su llave, si tiene.
pub(crate) fn target_and_key(db: &Db, id: u32) -> AppResult<(Target, Option<String>)> {
    let c = db.conn();
    let s = store::get(&c, id)?.data;
    let key = s.key_id.map(|k| keys::get(&c, k)).transpose()?;
    Ok((s.target, key.map(|k| k.path)))
}

/// Configuración efectiva según `ssh -G` (no se guarda).
#[tauri::command]
pub fn server_effective_config(db: State<'_, Db>, id: u32) -> AppResult<EffectiveConfig> {
    let (target, key) = target_and_key(&db, id)?; // suelta el lock antes de ssh
    let ssh = crate::core::binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    Ok(ssh_config::effective(&ssh, &target, key.as_deref())?)
}

/// Abre `ssh` al servidor en una pestaña de terminal: interactiva, así que aquí se
/// acepta una host key nueva (R4). Cada terminal tiene su conexión; la primera
/// la ofrece además a rsync (ADR-018).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn terminal_open_ssh(
    app: AppHandle,
    window: tauri::Window,
    pm: State<'_, ProcessManager>,
    terms: State<'_, Terminals>,
    db: State<'_, Db>,
    id: u32,
    cols: u16,
    rows: u16,
    output: Sink,
) -> AppResult<u32> {
    let size = terminal::size(cols, rows)?;
    let (target, key) = target_and_key(&db, id)?;
    let ssh = crate::core::binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    let control = terminal::ssh::control_dir(Path::new("/tmp"));
    if control.is_none() {
        tracing::warn!(
            id,
            "sin carpeta de ControlMaster: la conexión no se comparte"
        );
    }
    let mut cmd = terminal::pty_command(ssh);
    cmd.args(terminal::ssh::ssh_args(
        &target,
        key.as_deref(),
        control.as_deref(),
    ));
    let term = terms.open(
        window.label(),
        &pm,
        cmd,
        size,
        output,
        terminal::notify_exit(app),
    )?;
    tracing::info!(id, term, "terminal ssh abierta");
    act::record(
        &db,
        Module::Ssh,
        Action::SessionOpened,
        Status::Ok,
        Some(Entity::Server(id)),
        None,
    );
    Ok(term)
}

/// Comprobación real y no interactiva (`ssh BatchMode`). Asíncrona: tarda hasta
/// `reach::LIMIT` y no debe bloquear el hilo principal.
#[tauri::command]
pub async fn server_check(db: State<'_, Db>, id: u32) -> AppResult<reach::ReachResult> {
    let (target, key) = target_and_key(&db, id)?;
    let ssh = crate::core::binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    let r =
        tauri::async_runtime::spawn_blocking(move || reach::check(&ssh, &target, key.as_deref()))
            .await
            .map_err(AppError::internal)?
            .map_err(io_err)?;
    tracing::info!(id, reach = ?r.reach, ms = r.elapsed_ms, "comprobación de conectividad");
    let (status, detail) = match r.reach {
        reach::Reach::Ok => (Status::Ok, None),
        _ => (Status::Error, r.detail.clone().map(Msg::raw)),
    };
    act::record(
        &db,
        Module::Ssh,
        Action::Connectivity,
        status,
        Some(Entity::Server(id)),
        detail,
    );
    Ok(r)
}

fn keygen() -> AppResult<PathBuf> {
    crate::core::binaries::resolve("ssh-keygen", &[]).ok_or_else(|| {
        AppError::Internal(Msg::BinaryMissing {
            name: "ssh-keygen".into(),
        })
    })
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::internal(e)
}

#[tauri::command]
pub fn key_list(db: State<'_, Db>) -> AppResult<Vec<Key>> {
    Ok(keys::list(&db.conn())?)
}

/// Estado actual en disco (no se guarda).
#[tauri::command]
pub fn key_check(db: State<'_, Db>, id: u32) -> AppResult<KeyCheck> {
    let path = keys::get(&db.conn(), id)?.path;
    Ok(keys::check(&keygen()?, Path::new(&path)))
}

/// Registra una llave por referencia (se guarda la ruta) o importándola (copia
/// 0600 propia; el original no se toca). Con permisos amplios en una referencia,
/// pide confirmación y solo con `fix_perms` hace `chmod 0600` (spec 7.6).
#[tauri::command]
pub fn key_register(
    db: State<'_, Db>,
    root: State<'_, KeysRoot>,
    path: String,
    name: String,
    import: bool,
    fix_perms: bool,
) -> AppResult<Key> {
    let src = expand_home(path.trim(), std::env::home_dir().as_deref());
    let name = name.trim();
    if !src.is_absolute() {
        return Err(Msg::PathNotAbsolute.into());
    }
    if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(Msg::NameLength.into());
    }
    let kg = keygen()?;
    let usable = |c: &KeyCheck| match c.status {
        KeyStatus::Missing => Err(AppError::from(Msg::PathMissing)),
        KeyStatus::NotAKey => Err(Msg::NotAKey.into()),
        _ => Ok(()),
    };
    let c = keys::check(&kg, &src);
    usable(&c)?;

    if !import {
        if !c.perms_ok {
            // Antes de pedir el chmod: que sea una llave (sin tocar el original).
            let status =
                keys::probe(&kg, &src, &root.0).map_err(|_| AppError::from(Msg::NotAKey))?;
            usable(&KeyCheck {
                status,
                ..c.clone()
            })?;
            if !fix_perms {
                return Err(AppError::NeedsConfirmation(vec![Msg::KeyPerms {
                    path: src.display().to_string(),
                    mode: format!("{:04o}", c.mode),
                }]));
            }
            keys::fix_perms(&src).map_err(io_err)?;
            usable(&keys::check(&kg, &src))?;
        }
        let k = keys::insert(&db.conn(), name, &src, false)?;
        tracing::info!(id = k.id, imported = false, "llave registrada");
        act::record(
            &db,
            Module::Server,
            Action::KeyRegistered,
            Status::Ok,
            Some(Entity::Name(k.name.clone())),
            None,
        );
        return Ok(k);
    }

    let copy = keys::copy_private(&src, &root.0).map_err(|e| match e.kind() {
        std::io::ErrorKind::FileTooLarge => {
            AppError::from(Msg::FileTooLarge { path: path.clone() })
        }
        _ => io_err(e),
    })?;
    let res = usable(&keys::check(&kg, &copy))
        .and_then(|()| Ok(keys::insert(&db.conn(), name, &copy, true)?));
    if res.is_err() {
        let _ = keys::delete_copy(&copy, &root.0); // solo la copia recién hecha
    }
    let k = res?;
    tracing::info!(id = k.id, imported = true, "llave registrada");
    act::record(
        &db,
        Module::Server,
        Action::KeyRegistered,
        Status::Ok,
        Some(Entity::Name(k.name.clone())),
        None,
    );
    Ok(k)
}

/// Quita la llave del inventario. Una referencia nunca toca el archivo; de una
/// importada se borra solo la copia propia (la UI ya pidió confirmación).
#[tauri::command]
pub fn key_delete(db: State<'_, Db>, root: State<'_, KeysRoot>, id: u32) -> AppResult<()> {
    let k = keys::remove(&db.conn(), id)?;
    if k.imported {
        keys::delete_copy(Path::new(&k.path), &root.0).map_err(io_err)?;
    }
    tracing::info!(id, imported = k.imported, "llave borrada");
    act::record(
        &db,
        Module::Server,
        Action::KeyDeleted,
        Status::Info,
        Some(Entity::Name(k.name)),
        None,
    );
    Ok(())
}

/// Alias de `~/.ssh/config` que aún no son servidores, para importarlos.
#[tauri::command]
pub fn server_ssh_aliases(db: State<'_, Db>) -> AppResult<Vec<String>> {
    let home = std::env::home_dir().ok_or_else(|| AppError::internal("sin HOME"))?;
    let used: Vec<String> = store::list(&db.conn())?
        .into_iter()
        .filter_map(|s| match s.data.target {
            Target::Alias { alias } => Some(alias),
            Target::Host { .. } => None,
        })
        .collect();
    let mut all = aliases::list(&home);
    all.retain(|a| !used.contains(a));
    Ok(all)
}

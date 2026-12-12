pub mod aliases;
#[allow(dead_code)] // temporal: los comandos de llaves llegan en la tarea 3
pub mod keys;
pub mod ssh_config;
pub mod store;

use tauri::State;

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use ssh_config::{EffectiveConfig, SshConfigError};
use store::{Server, ServerInput, StoreError, Target};

impl From<StoreError> for AppError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Sqlite(e) => AppError::Internal(e.to_string()),
            e => AppError::InvalidArgument(e.to_string()),
        }
    }
}

impl From<SshConfigError> for AppError {
    fn from(e: SshConfigError) -> Self {
        AppError::Internal(e.to_string())
    }
}

#[tauri::command]
pub fn server_list(db: State<'_, Db>) -> AppResult<Vec<Server>> {
    Ok(store::list(&db.conn())?)
}

#[tauri::command]
pub fn server_create(db: State<'_, Db>, input: ServerInput) -> AppResult<Server> {
    let s = store::create(&db.conn(), input)?;
    tracing::info!(id = s.id, "servidor creado");
    Ok(s)
}

#[tauri::command]
pub fn server_update(db: State<'_, Db>, id: u32, input: ServerInput) -> AppResult<Server> {
    Ok(store::update(&db.conn(), id, input)?)
}

/// Borra el servidor del inventario. Ningún archivo del usuario se toca.
#[tauri::command]
pub fn server_delete(db: State<'_, Db>, id: u32) -> AppResult<()> {
    store::delete(&db.conn(), id)?;
    tracing::info!(id, "servidor borrado");
    Ok(())
}

/// Configuración efectiva según `ssh -G` (no se guarda).
#[tauri::command]
pub fn server_effective_config(db: State<'_, Db>, id: u32) -> AppResult<EffectiveConfig> {
    let target = store::get(&db.conn(), id)?.data.target; // suelta el lock antes de ssh
    let ssh = crate::core::binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    Ok(ssh_config::effective(&ssh, &target)?)
}

/// Alias de `~/.ssh/config` que aún no son servidores, para importarlos.
#[tauri::command]
pub fn server_ssh_aliases(db: State<'_, Db>) -> AppResult<Vec<String>> {
    let home = std::env::home_dir().ok_or_else(|| AppError::Internal("sin HOME".into()))?;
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

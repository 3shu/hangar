//! Repositorios Git (spec §5, ADR-011).

pub mod git;
pub mod store;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tauri::{AppHandle, Manager, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult, Msg};
use crate::core::process::{ProcessManager, run_limited};
use crate::features::activity::{self as act, Action, Entity, Module, Status};
use crate::features::terminal::{self, env, session::Sink, session::Terminals};
use git::{Git, GitError, RepoStatus, SyncOp};
use store::Repo;

impl From<GitError> for AppError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::NotARepo => Msg::NotARepo.into(),
            GitError::NoBinary => AppError::Internal(Msg::BinaryMissing { name: "git".into() }),
            GitError::Timeout => AppError::Internal(Msg::GitTimeout),
            GitError::Failed(text) if text.is_empty() => AppError::Internal(Msg::GitFailed),
            GitError::Failed(text) => AppError::Internal(Msg::raw(text)),
            GitError::Io(e) => AppError::internal(e),
        }
    }
}

/// Ruta absoluta de una carpeta existente, recibida del frontend.
fn local_dir(p: &str) -> AppResult<PathBuf> {
    if p.len() > 4096 || p.chars().any(char::is_control) {
        return Err(Msg::PathInvalid.into());
    }
    let p = expand_home(p, std::env::home_dir().as_deref());
    if !p.is_absolute() {
        return Err(Msg::PathNotAbsolute.into());
    }
    if !p.is_dir() {
        return Err(Msg::FolderMissing.into());
    }
    Ok(p)
}

/// `~` y `~/…` → carpeta personal. `~otro` no se expande.
pub(crate) fn expand_home(p: &str, home: Option<&Path>) -> PathBuf {
    match (p.strip_prefix('~'), home) {
        (Some(rest), Some(h)) if rest.is_empty() || rest.starts_with('/') => {
            h.join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(p),
    }
}

/// git puede tardar: fuera del hilo de IPC.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppHandle) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app))
        .await
        .map_err(AppError::internal)?
}

fn repo_path(app: &AppHandle, id: u32) -> AppResult<PathBuf> {
    let r = store::get(&app.state::<Db>().conn(), id)?;
    Ok(PathBuf::from(r.path))
}

#[tauri::command]
pub fn repo_list(db: State<'_, Db>) -> AppResult<Vec<Repo>> {
    Ok(store::list(&db.conn())?)
}

/// Registra el repo que contiene `path` (se guarda su raíz).
#[tauri::command]
pub async fn repo_add(app: AppHandle, path: String) -> AppResult<Repo> {
    blocking(app, move |app| {
        let top = Git::find()?.toplevel(&local_dir(&path)?)?;
        let name = top.file_name().map(|n| n.to_string_lossy().into_owned());
        let (Some(name), Some(top)) = (name, top.to_str()) else {
            return Err(Msg::PathNotUtf8.into());
        };
        let r = store::add(&app.state::<Db>().conn(), &name, top)?;
        tracing::info!(id = r.id, "repositorio registrado");
        Ok(r)
    })
    .await
}

/// Solo quita el registro; la carpeta no se toca.
#[tauri::command]
pub fn repo_delete(db: State<'_, Db>, id: u32) -> AppResult<()> {
    Ok(store::delete(&db.conn(), id)?)
}

/// Repos bajo `root` que aún no están registrados.
#[tauri::command]
pub async fn repo_scan(app: AppHandle, root: String) -> AppResult<Vec<String>> {
    blocking(app, move |app| {
        let found = git::scan(&local_dir(&root)?);
        let known: Vec<String> = store::list(&app.state::<Db>().conn())?
            .into_iter()
            .map(|r| r.path)
            .collect();
        Ok(found
            .into_iter()
            .filter_map(|p| p.to_str().map(str::to_owned))
            .filter(|p| !known.contains(p))
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn repo_status(app: AppHandle, id: u32) -> AppResult<RepoStatus> {
    blocking(app, move |app| {
        Ok(Git::find()?.status(&repo_path(app, id)?)?)
    })
    .await
}

/// fetch, pull `--ff-only` o push; devuelve el estado resultante.
#[tauri::command]
pub async fn repo_sync(app: AppHandle, id: u32, op: SyncOp) -> AppResult<RepoStatus> {
    blocking(app, move |app| {
        let (git, dir) = (Git::find()?, repo_path(app, id)?);
        tracing::info!(id, ?op, "git");
        let action = match op {
            SyncOp::Fetch => Action::Fetch,
            SyncOp::Pull => Action::Pull,
            SyncOp::Push => Action::Push,
        };
        let db = app.state::<Db>();
        if let Err(e) = git.sync(&dir, op) {
            // El mensaje no va al log; a la actividad va redactado (ADR-015).
            tracing::warn!(id, ?op, "git falló");
            let e = AppError::from(e);
            act::record(
                &db,
                Module::Git,
                action,
                Status::Error,
                Some(Entity::Repo(id)),
                act::detail_of(&e),
            );
            return Err(e);
        }
        act::record(
            &db,
            Module::Git,
            action,
            Status::Ok,
            Some(Entity::Repo(id)),
            None,
        );
        Ok(git.status(&dir)?)
    })
    .await
}

/// `open -b com.microsoft.VSCode`: no necesita `code` en el PATH.
#[tauri::command]
pub async fn repo_open_editor(app: AppHandle, id: u32) -> AppResult<()> {
    blocking(app, move |app| {
        let mut c = Command::new("/usr/bin/open");
        c.args(["-b", "com.microsoft.VSCode"])
            .arg(repo_path(app, id)?);
        let out = run_limited(&mut c, Duration::from_secs(10), 0).map_err(GitError::Io)?;
        match out.status {
            Some(s) if s.success() => Ok(()),
            _ => Err(AppError::Internal(Msg::VscodeFailed)),
        }
    })
    .await
}

/// Shell de login en la carpeta del repo.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn repo_open_terminal(
    app: AppHandle,
    window: tauri::Window,
    pm: State<'_, ProcessManager>,
    terms: State<'_, Terminals>,
    id: u32,
    cols: u16,
    rows: u16,
    output: Sink,
) -> AppResult<u32> {
    let size = terminal::size(cols, rows)?;
    let dir = repo_path(&app, id)?;
    if !dir.is_dir() {
        return Err(Msg::FolderMissing.into());
    }
    let mut cmd = terminal::pty_command(env::login_shell());
    cmd.arg("-l");
    cmd.cwd(dir);
    Ok(terms.open(
        window.label(),
        &pm,
        cmd,
        size,
        output,
        terminal::notify_exit(app),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expande_la_carpeta_personal() {
        let h = Some(Path::new("/Users/yo"));
        assert_eq!(expand_home("~", h), PathBuf::from("/Users/yo"));
        assert_eq!(
            expand_home("~/Documents/apps/", h),
            PathBuf::from("/Users/yo/Documents/apps/")
        );
        assert_eq!(expand_home("~otro/x", h), PathBuf::from("~otro/x"));
        assert_eq!(expand_home("/abs/~/x", h), PathBuf::from("/abs/~/x"));
        assert_eq!(expand_home("~/x", None), PathBuf::from("~/x"));
    }
}

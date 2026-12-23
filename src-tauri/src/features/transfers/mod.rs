//! Transferencias rsync sobre SSH (spec 7.5, ADR-007).

pub mod rsync;
pub mod runner;
pub mod store;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::core::binaries;
use crate::core::db::Db;
use crate::core::error::{AppError, AppResult, Msg};
use crate::features::activity::{self as act, Action, Entity, Module, Status};
use crate::features::servers::{self, ssh_config::SshConfigError, store::Environment};
use crate::features::terminal;
use rsync::{Direction, Progress, RsyncError};
use runner::{Outcome, Transfers};
use store::{Transfer, TransferInput, TransferStatus};

impl From<RsyncError> for AppError {
    fn from(e: RsyncError) -> Self {
        AppError::InvalidArgument(match e {
            RsyncError::Unsupported => Msg::RsyncUnsupported,
            RsyncError::LocalNotAbsolute => Msg::PathNotAbsolute,
            RsyncError::RemoteEmpty => Msg::RemoteEmpty,
            RsyncError::Quote(_) => Msg::Quote,
            RsyncError::BadPath(_) => Msg::PathInvalid,
        })
    }
}

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub id: u32,
    pub progress: Progress,
}

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct TransferFinished {
    pub id: u32,
    pub status: TransferStatus,
    #[specta(type = u32)] // `number` en TS: exacto hasta 2^53
    pub bytes: u64,
    pub error: Option<Msg>,
}

#[tauri::command]
pub fn transfer_list(db: State<'_, Db>) -> AppResult<Vec<Transfer>> {
    Ok(store::list(&db.conn())?)
}

/// Lanza una transferencia. En Production, o si una descarga sobrescribiría algo
/// local, falla con `NeedsConfirmation` hasta que se repite con `confirmed`.
#[tauri::command]
pub fn transfer_start(
    app: AppHandle,
    db: State<'_, Db>,
    transfers: State<'_, Transfers>,
    input: TransferInput,
    confirmed: bool,
) -> AppResult<Transfer> {
    let server = servers::store::get(&db.conn(), input.server_id)?;
    check_local(&input)?;
    let mut why = Vec::new();
    if server.data.environment == Environment::Production {
        why.push(Msg::ProductionTransfer {
            server: server.data.name.clone(),
        });
    }
    if input.direction == Direction::Download
        && let Some(p) = overwrites(Path::new(&input.local_path), &input.remote_path)
    {
        why.push(Msg::Overwrites {
            path: p.display().to_string(),
        });
    }
    if !why.is_empty() && !confirmed {
        return Err(AppError::NeedsConfirmation(why));
    }
    let rsync = binaries::resolve("rsync", &[]).ok_or(RsyncError::Unsupported)?;
    rsync::check_version(&binaries::version(&rsync).unwrap_or_default())?;
    let ssh = binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    let (target, key) = servers::target_and_key(&db, input.server_id)?;
    let control = terminal::ssh::control_dir(Path::new("/tmp"));
    let args = rsync::rsync_args(
        &ssh,
        &target,
        key.as_deref(),
        control.as_deref(),
        input.direction,
        &input.local_path,
        &input.remote_path,
    )?;
    let t = store::create(&db.conn(), &input)?;
    let mut cmd = Command::new(&rsync);
    cmd.args(&args);
    let (id, a, b) = (t.id, app.clone(), app.clone());
    let started = transfers.start(
        id,
        cmd,
        move |progress| emit(&a, TransferProgress { id, progress }),
        move |outcome, bytes| done(&b, id, outcome, bytes),
    );
    if let Err(e) = started {
        let err = AppError::internal(&e);
        done(
            &app,
            id,
            Outcome::Failed(Msg::Internal {
                text: e.to_string(),
            }),
            0,
        );
        return Err(err);
    }
    tracing::info!(id, server = input.server_id, direction = ?input.direction, "transferencia iniciada");
    Ok(t)
}

/// Asíncrono: espera a que rsync termine (≤ plazos de terminación).
#[tauri::command]
pub async fn transfer_cancel(app: AppHandle, id: u32) -> AppResult<bool> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Transfers>().cancel(id))
        .await
        .map_err(AppError::internal)
}

/// Errores claros antes de lanzar: origen local que no existe o carpeta de destino
/// ausente. La ruta remota la valida rsync.
fn check_local(t: &TransferInput) -> Result<(), AppError> {
    let p = Path::new(&t.local_path);
    if !p.is_absolute() {
        return Err(RsyncError::LocalNotAbsolute.into());
    }
    let ok = match t.direction {
        Direction::Upload => p.exists(),
        Direction::Download => p.parent().is_some_and(Path::is_dir),
    };
    match (ok, t.direction) {
        (true, _) => Ok(()),
        (false, Direction::Upload) => Err(Msg::PathMissing.into()),
        (false, Direction::Download) => Err(Msg::FolderMissing.into()),
    }
}

/// Destino local efectivo de una descarga (semántica de rsync): si `local` es una
/// carpeta (existente o con `/` final) y el remoto no acaba en `/`, rsync escribe
/// en `local/<nombre remoto>`.
fn download_dest(local: &Path, remote: &str) -> PathBuf {
    let into = local.is_dir() || local.as_os_str().to_string_lossy().ends_with('/');
    match Path::new(remote).file_name() {
        Some(name) if into && !remote.ends_with('/') => local.join(name),
        _ => local.to_path_buf(),
    }
}

/// Lo que la descarga sobrescribiría: un archivo o una carpeta con contenido.
/// ponytail: aviso por destino, no por archivo; listar cada archivo exigiría un
/// `rsync -n` previo.
fn overwrites(local: &Path, remote: &str) -> Option<PathBuf> {
    let d = download_dest(local, remote);
    let used = match fs::symlink_metadata(&d) {
        Ok(m) if m.is_dir() => fs::read_dir(&d).map_or(true, |mut r| r.next().is_some()),
        Ok(_) => true,
        Err(_) => false,
    };
    used.then_some(d)
}

fn done(app: &AppHandle, id: u32, outcome: Outcome, bytes: u64) {
    let (status, error) = match outcome {
        Outcome::Completed => (TransferStatus::Completed, None),
        Outcome::Canceled => (TransferStatus::Canceled, None),
        Outcome::Failed(e) => (TransferStatus::Failed, Some(e)),
    };
    let (action, st) = match status {
        TransferStatus::Completed => (Action::Completed, Status::Ok),
        TransferStatus::Canceled => (Action::Canceled, Status::Info),
        _ => (Action::Failed, Status::Error),
    };
    act::record_app(
        app,
        Module::Transfer,
        action,
        st,
        Some(Entity::Transfer(id)),
        error.clone(),
    );
    if let Some(db) = app.try_state::<Db>()
        && let Err(e) = store::finish(&db.conn(), id, status, bytes, error.as_ref())
    {
        tracing::warn!(id, error = %e, "no se pudo guardar el final de la transferencia");
    }
    emit(
        app,
        TransferFinished {
            id,
            status,
            bytes,
            error,
        },
    );
}

fn emit<E: tauri_specta::Event + Serialize + Clone>(app: &AppHandle, e: E) {
    if let Err(err) = e.emit(app) {
        tracing::warn!(error = %err, "no se pudo emitir el evento de transferencia");
    }
}

/// Al arrancar: marca como fallidas las que quedaron a medias.
pub fn reconcile(db: &Db) {
    match store::fail_interrupted(&db.conn()) {
        Ok(0) => {}
        Ok(n) => tracing::info!(n, "transferencias interrumpidas marcadas como fallidas"),
        Err(e) => tracing::warn!(error = %e, "no se pudo revisar el historial de transferencias"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::servers::sshd_fixture::{Sshd, keygen};
    use crate::features::servers::store::Target;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[test]
    fn destino_de_descarga() {
        let dir = std::env::temp_dir().join(format!("hangar-dest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("vacia")).unwrap();
        fs::create_dir_all(dir.join("llena")).unwrap();
        fs::write(dir.join("llena/a"), b"").unwrap();
        fs::write(dir.join("f.txt"), b"").unwrap();
        let w = |l: &str, r: &str| overwrites(&dir.join(l), r);

        // Carpeta existente + remoto sin `/` final: escribe dentro.
        assert_eq!(w("llena", "x/a"), Some(dir.join("llena/a")));
        assert_eq!(w("llena", "x/b"), None);
        // Remoto con `/` final: el contenido va a la carpeta misma.
        assert_eq!(w("llena", "x/"), Some(dir.join("llena")));
        assert_eq!(w("vacia", "x/"), None);
        // Archivo existente o nuevo.
        assert_eq!(w("f.txt", "f.txt"), Some(dir.join("f.txt")));
        assert_eq!(w("nuevo.txt", "f.txt"), None);
        // `/` final en una carpeta que aún no existe: rsync la crea.
        assert_eq!(w("nueva/", "f.txt"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Subida, descarga y cancelación reales contra el `sshd` del contenedor.
    /// `cargo test --lib -- --ignored rsync_contenedor`.
    #[test]
    #[ignore]
    fn rsync_contenedor() {
        let dir = std::env::temp_dir().join(format!("hangar-rsync-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("down")).unwrap();
        let key = keygen(&dir, "id");
        let sshd = Sshd::start(&key.with_extension("pub"));
        fs::write(dir.join("config"), b"").unwrap();
        fs::write(dir.join("kh"), &sshd.scanned).unwrap();
        // `ssh` aislado: sin la configuración ni el known_hosts del usuario.
        let wrapper = dir.join("ssh");
        fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexec /usr/bin/ssh -F '{0}/config' -o 'UserKnownHostsFile={0}/kh' \
                 -o GlobalKnownHostsFile=/dev/null \"$@\"\n",
                dir.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        let big = dir.join("big.bin");
        let ok = Command::new("mkfile")
            .args(["-n", "64m"])
            .arg(&big)
            .status()
            .unwrap();
        assert!(ok.success());
        // SAFETY: prueba ignorada que se corre sola; nada más lee el entorno a la vez.
        unsafe { std::env::remove_var("SSH_AUTH_SOCK") };

        let target = Target::Host {
            host: "127.0.0.1".into(),
            port: Some(sshd.port),
            user: Some("hangar".into()),
        };
        let rsync = binaries::resolve("rsync", &[]).unwrap();
        rsync::check_version(&binaries::version(&rsync).unwrap()).unwrap();
        let transfers = Transfers::new(Default::default());
        let run = |id, dir_: Direction, local: &str, remote: &str, bwlimit: Option<&str>| {
            let args =
                rsync::rsync_args(&wrapper, &target, key.to_str(), None, dir_, local, remote)
                    .unwrap();
            let mut cmd = Command::new(&rsync);
            if let Some(b) = bwlimit {
                cmd.arg(format!("--bwlimit={b}"));
            }
            cmd.args(args);
            let seen = Arc::new(Mutex::new(Vec::new()));
            let (tx, rx) = mpsc::channel();
            let s = seen.clone();
            transfers
                .start(
                    id,
                    cmd,
                    move |p| s.lock().unwrap().push(p.percent),
                    move |o, b| tx.send((o, b)).unwrap(),
                )
                .unwrap();
            (rx, seen)
        };

        let (rx, seen) = run(
            1,
            Direction::Upload,
            big.to_str().unwrap(),
            "big.bin",
            Some("16m"),
        );
        let (o, bytes) = rx.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!((o, bytes), (Outcome::Completed, 64 << 20));
        let seen = seen.lock().unwrap().clone();
        assert!(seen.len() >= 2 && seen.last() == Some(&100), "{seen:?}");

        let down = dir.join("down/big.bin");
        let (rx, _) = run(
            2,
            Direction::Download,
            down.to_str().unwrap(),
            "big.bin",
            None,
        );
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(60)).unwrap().0,
            Outcome::Completed
        );
        assert_eq!(fs::metadata(&down).unwrap().len(), 64 << 20);

        let (rx, _) = run(
            3,
            Direction::Upload,
            big.to_str().unwrap(),
            "otro.bin",
            Some("1m"),
        );
        std::thread::sleep(Duration::from_secs(2));
        assert!(transfers.cancel(3));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap().0,
            Outcome::Canceled
        );
        let alive = Command::new("pgrep")
            .args(["-f", "otro.bin"])
            .status()
            .is_ok_and(|s| s.success());
        assert!(!alive, "quedó rsync o ssh vivo");

        let (rx, _) = run(
            4,
            Direction::Download,
            down.to_str().unwrap(),
            "no-existe",
            None,
        );
        let (o, _) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(
            matches!(&o, Outcome::Failed(Msg::Raw { text }) if text.contains("no-existe")),
            "{o:?}"
        );

        // Directorio con subcarpeta y espacios, ida y vuelta.
        let tree = dir.join("mi carpeta");
        fs::create_dir_all(tree.join("sub dir")).unwrap();
        fs::write(tree.join("a.txt"), "uno").unwrap();
        fs::write(tree.join("sub dir/b ñ.txt"), "dos").unwrap();
        let back = dir.join("vuelta");
        fs::create_dir(&back).unwrap();
        for (id, d, local, remote) in [
            (5, Direction::Upload, &tree, "remota/"),
            (6, Direction::Download, &back, "remota/mi carpeta"),
        ] {
            let (rx, _) = run(id, d, local.to_str().unwrap(), remote, None);
            let (o, _) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            assert_eq!(o, Outcome::Completed, "transferencia {id}");
        }
        let same = Command::new("diff")
            .arg("-r")
            .arg(&tree)
            .arg(back.join("mi carpeta"))
            .output()
            .unwrap();
        assert!(same.status.success(), "{same:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}

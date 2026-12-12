//! Túneles SSH `-L`/`-R`/`-D` (spec 7.4): un `ssh -N` supervisado por túnel.

pub mod ssh;
pub mod store;
pub mod supervisor;

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::core::db::Db;
use crate::core::error::{AppError, AppResult};
use crate::features::servers::{self, ssh_config::SshConfigError, store::Target};
use store::{Tunnel, TunnelInput, TunnelKind};
use supervisor::{TunnelState, Tunnels};

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TunnelView {
    #[serde(flatten)]
    pub tunnel: Tunnel,
    pub state: TunnelState,
}

#[tauri::command]
pub fn tunnel_list(db: State<'_, Db>, tunnels: State<'_, Tunnels>) -> AppResult<Vec<TunnelView>> {
    Ok(store::list(&db.conn())?
        .into_iter()
        .map(|t| TunnelView {
            state: tunnels.state(t.id),
            tunnel: t,
        })
        .collect())
}

#[tauri::command]
pub fn tunnel_create(db: State<'_, Db>, input: TunnelInput) -> AppResult<Tunnel> {
    let t = store::create(&db.conn(), input)?;
    tracing::info!(id = t.id, server = t.data.server_id, "túnel creado");
    Ok(t)
}

fn ensure_stopped(tunnels: &Tunnels, id: u32) -> AppResult<()> {
    if tunnels.is_running(id) {
        return Err(AppError::InvalidArgument(
            "detén el túnel antes de editarlo o borrarlo".into(),
        ));
    }
    Ok(())
}

#[tauri::command]
pub fn tunnel_update(
    db: State<'_, Db>,
    tunnels: State<'_, Tunnels>,
    id: u32,
    input: TunnelInput,
) -> AppResult<Tunnel> {
    ensure_stopped(&tunnels, id)?;
    Ok(store::update(&db.conn(), id, input)?)
}

#[tauri::command]
pub fn tunnel_delete(db: State<'_, Db>, tunnels: State<'_, Tunnels>, id: u32) -> AppResult<()> {
    ensure_stopped(&tunnels, id)?;
    store::delete(&db.conn(), id)?;
    tunnels.stop(id); // limpia un `Failed` que quedara en memoria
    tracing::info!(id, "túnel borrado");
    Ok(())
}

/// Asíncrono: si el túnel ya corría, `start` espera a que el proceso anterior termine.
#[tauri::command]
pub async fn tunnel_start(app: AppHandle, id: u32) -> AppResult<()> {
    blocking(move || {
        let db = app.state::<Db>();
        let t = store::get(&db.conn(), id)?;
        store::set_enabled(&db.conn(), id, true)?;
        launch(&db, &app.state::<Tunnels>(), &t)
    })
    .await
}

#[tauri::command]
pub async fn tunnel_stop(app: AppHandle, id: u32) -> AppResult<()> {
    blocking(move || {
        store::set_enabled(&app.state::<Db>().conn(), id, false)?;
        app.state::<Tunnels>().stop(id);
        Ok(())
    })
    .await
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

/// Lee destino y llave en este momento: un cambio del servidor vale al reiniciar.
fn launch(db: &Db, tunnels: &Tunnels, t: &Tunnel) -> AppResult<()> {
    let (target, key) = servers::target_and_key(db, t.data.server_id)?;
    let ssh = crate::core::binaries::resolve("ssh", &[]).ok_or(SshConfigError::NoBinary)?;
    launch_with(tunnels, t, &target, key.as_deref(), ssh, Vec::new());
    Ok(())
}

/// `extra` va antes de los argumentos del túnel (las pruebas aíslan la config).
fn launch_with(
    tunnels: &Tunnels,
    t: &Tunnel,
    target: &Target,
    key: Option<&str>,
    ssh: PathBuf,
    mut extra: Vec<String>,
) {
    extra.extend(ssh::tunnel_args(&t.data, target, key));
    let local = (t.data.kind != TunnelKind::Remote).then_some(t.data.listen_port);
    tunnels.start(t.id, local, move || {
        let mut c = Command::new(&ssh);
        c.args(&extra);
        c
    });
}

/// Levanta los túneles que quedaron activos. Un fallo no detiene el resto.
pub fn autostart(app: &AppHandle) {
    let db = app.state::<Db>();
    let tunnels = app.state::<Tunnels>();
    let all = match store::list(&db.conn()) {
        Ok(all) => all,
        Err(e) => return tracing::warn!(error = %e, "no se pudieron leer los túneles"),
    };
    for t in all.iter().filter(|t| t.enabled) {
        if let Err(e) = launch(&db, &tunnels, t) {
            tracing::warn!(id = t.id, error = %e, "no se pudo levantar el túnel");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::process::ProcessManager;
    use crate::features::servers::sshd_fixture::{Sshd, keygen};
    use std::io::Read;
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    fn wait_state(t: &Tunnels, id: u32, want: &TunnelState) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while t.state(id) != *want {
            assert!(Instant::now() < deadline, "estado: {:?}", t.state(id));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn pgrep(pattern: &str) -> bool {
        Command::new("pgrep")
            .args(["-f", pattern])
            .status()
            .is_ok_and(|s| s.success())
    }

    /// `-L` y `-R` reales contra el `sshd` del contenedor.
    /// `cargo test --lib -- --ignored tunel_local_contenedor`.
    #[test]
    #[ignore]
    fn tunel_local_contenedor() {
        let dir = std::env::temp_dir().join(format!("hangar-tun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = keygen(&dir, "id");
        let sshd = Sshd::start(&key.with_extension("pub"));
        std::fs::write(dir.join("config"), b"").unwrap();
        std::fs::write(dir.join("kh"), &sshd.scanned).unwrap();
        let extra = vec![
            "-F".into(),
            dir.join("config").display().to_string(),
            "-o".into(),
            format!("UserKnownHostsFile={}", dir.join("kh").display()),
            "-o".into(),
            "GlobalKnownHostsFile=/dev/null".into(),
        ];
        let target = Target::Host {
            host: "127.0.0.1".into(),
            port: Some(sshd.port),
            user: Some("hangar".into()),
        };
        // SAFETY: prueba ignorada que se corre sola; nada más lee el entorno a la vez.
        unsafe { std::env::remove_var("SSH_AUTH_SOCK") };
        let tunnels = Tunnels::new(ProcessManager::default(), |_| {});
        let tunnel = |id, kind, listen_port| Tunnel {
            id,
            data: TunnelInput {
                server_id: 1,
                name: "t".into(),
                kind,
                listen_port,
                target_host: Some("127.0.0.1".into()),
                target_port: Some(22),
            },
            enabled: true,
        };
        let ssh = PathBuf::from("/usr/bin/ssh");

        let listen = free_port();
        let local = tunnel(1, TunnelKind::Local, listen);
        launch_with(
            &tunnels,
            &local,
            &target,
            key.to_str(),
            ssh.clone(),
            extra.clone(),
        );
        wait_state(&tunnels, 1, &TunnelState::Active);
        let mut banner = [0u8; 7];
        TcpStream::connect(("127.0.0.1", listen))
            .unwrap()
            .read_exact(&mut banner)
            .unwrap();
        assert_eq!(&banner, b"SSH-2.0");

        let remote = tunnel(2, TunnelKind::Remote, 9000);
        launch_with(&tunnels, &remote, &target, key.to_str(), ssh, extra);
        wait_state(&tunnels, 2, &TunnelState::Active);

        tunnels.stop(1);
        tunnels.stop(2);
        assert_eq!(tunnels.state(1), TunnelState::Stopped);
        assert!(!pgrep(&format!("127.0.0.1:{listen}")));
        assert!(!pgrep("9000:127.0.0.1:22"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

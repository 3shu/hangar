//! Argumentos de la sesión `ssh` en el PTY: ControlMaster sin persistencia y
//! ServerAlive (spec 7.2, R4, R8). La primera pestaña ofrece su conexión a rsync;
//! las demás abren la suya (ADR-018).

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use crate::features::servers::ssh_config::target_args;
use crate::features::servers::store::Target;

/// Límite de `sun_path` en macOS.
const SOCKET_MAX: usize = 104;
/// `%C`: SHA1 en hexadecimal.
const HASH: usize = 40;
/// Sufijo temporal que `ssh` añade al crear el socket del maestro.
const TEMP_SUFFIX: usize = 17;

/// Opciones de ControlMaster (si hay carpeta) y ServerAlive, más destino y llave.
pub fn ssh_args(t: &Target, key: Option<&str>, control: Option<&Path>) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(d) = control {
        a.extend([
            "-o".to_owned(),
            // No `auto`: cerrar la pestaña maestra cortaría las demás (ADR-018).
            "ControlMaster=yes".to_owned(),
            "-o".to_owned(),
            format!("ControlPath={}/%C", d.display()),
            // Gana a la de ~/.ssh/config (vale el primer valor): sin maestro demonizado.
            "-o".to_owned(),
            "ControlPersist=no".to_owned(),
        ]);
    }
    a.extend(
        [
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
        ]
        .map(str::to_owned),
    );
    a.extend(target_args(t, key));
    a
}

/// `base/hcm-<uid>`, privada (0700) y nuestra; `None` si no lo es o la ruta del
/// socket no cabe: la sesión abre igual, sin compartir la conexión. `$TMPDIR` de
/// macOS (48 bytes) no cabe con `%C` y el sufijo temporal: se usa `/tmp`, y el uid y
/// la comprobación de dueño evitan que otro usuario nos sirva su carpeta.
pub fn control_dir(base: &Path) -> Option<PathBuf> {
    // SAFETY: getuid no falla ni toca memoria.
    let uid = unsafe { libc::getuid() };
    let d = base.join(format!("hcm-{uid}"));
    if d.as_os_str().len() + 1 + HASH + TEMP_SUFFIX > SOCKET_MAX {
        return None;
    }
    match fs::create_dir(&d) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return None,
        _ => {}
    }
    let m = fs::symlink_metadata(&d).ok()?;
    if !m.is_dir() || m.uid() != uid {
        return None;
    }
    fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).ok()?;
    // Con `ControlMaster=yes`, ssh no borra el socket de un maestro muerto (ADR-018).
    for e in fs::read_dir(&d).ok()?.flatten() {
        if UnixStream::connect(e.path())
            .is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            let _ = fs::remove_file(e.path());
        }
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            // /tmp: el `$TMPDIR` de macOS ya es demasiado largo para el socket.
            let p = PathBuf::from(format!("/tmp/hangar-ssh-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn alias(a: &str) -> Target {
        Target::Alias { alias: a.into() }
    }

    fn hcm(base: &Path) -> PathBuf {
        base.join(format!("hcm-{}", unsafe { libc::getuid() }))
    }

    fn mode(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn args_con_control() {
        let a = ssh_args(&alias("web"), None, Some(Path::new("/t/hcm")));
        assert_eq!(
            a[..10],
            [
                "-o",
                "ControlMaster=yes",
                "-o",
                "ControlPath=/t/hcm/%C",
                "-o",
                "ControlPersist=no",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3"
            ]
        );
        assert_eq!(a[a.len() - 2..], ["--", "web"]);
        // Un `ControlPersist` de ~/.ssh/config dejaría un maestro fuera del ProcessManager.
        assert!(a.windows(2).any(|w| w == ["-o", "ControlPersist=no"]));
    }

    #[test]
    fn args_sin_control() {
        let a = ssh_args(&alias("web"), None, None);
        assert!(!a.iter().any(|x| x.starts_with("Control")));
        assert!(a.iter().any(|x| x == "ServerAliveInterval=15"));
    }

    #[test]
    fn args_con_llave() {
        let t = Target::Host {
            host: "h".into(),
            port: Some(22),
            user: Some("u".into()),
        };
        let a = ssh_args(&t, Some("/k"), None);
        let dd = a.iter().position(|x| x == "--").unwrap();
        let i = a.iter().position(|x| x == "-i").unwrap();
        assert_eq!(a[i + 1], "/k");
        assert!(i < dd);
        assert!(a[..dd].iter().any(|x| x == "IdentitiesOnly=yes"));
    }

    #[test]
    fn control_dir_crea_0700() {
        let t = TempDir::new("crea");
        let d = control_dir(&t.0).unwrap();
        assert_eq!(d, hcm(&t.0));
        assert_eq!(mode(&d), 0o700);
    }

    #[test]
    fn control_dir_aprieta_existente() {
        let t = TempDir::new("aprieta");
        let d = hcm(&t.0);
        fs::create_dir(&d).unwrap();
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(control_dir(&t.0), Some(d.clone()));
        assert_eq!(mode(&d), 0o700);
    }

    #[test]
    fn control_dir_ruta_larga() {
        let t = TempDir::new("larga");
        let long = t.0.join("x".repeat(80));
        fs::create_dir(&long).unwrap();
        assert_eq!(control_dir(&long), None);
    }

    #[test]
    fn control_dir_no_es_directorio() {
        let t = TempDir::new("archivo");
        fs::write(hcm(&t.0), b"").unwrap();
        assert_eq!(control_dir(&t.0), None);
    }

    #[test]
    fn control_dir_borra_solo_sockets_abandonados() {
        use std::os::unix::net::UnixListener;
        let t = TempDir::new("muerto");
        let d = control_dir(&t.0).unwrap();
        // Al soltar el listener el archivo queda sin nadie escuchando.
        drop(UnixListener::bind(d.join("abandonado")).unwrap());
        let _vivo = UnixListener::bind(d.join("vivo")).unwrap();
        control_dir(&t.0).unwrap();
        assert!(!d.join("abandonado").exists());
        assert!(d.join("vivo").exists());
    }

    #[test]
    fn control_dir_enlace_rechazado() {
        let t = TempDir::new("enlace");
        let real = t.0.join("real");
        fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, hcm(&t.0)).unwrap();
        assert_eq!(control_dir(&t.0), None);
    }

    /// La sesión en un PTY real: pregunta la huella, la acepta y deja el socket
    /// del maestro. `cargo test -- --ignored terminal_ssh_contenedor`.
    #[test]
    #[ignore]
    fn terminal_ssh_contenedor() {
        use crate::features::servers::sshd_fixture::{Sshd, keygen};
        use portable_pty::{CommandBuilder, PtySize, native_pty_system};
        use std::io::{Read, Write};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let t = TempDir::new("pty");
        let key = keygen(&t.0, "id");
        let sshd = Sshd::start(&key.with_extension("pub"));
        let control = control_dir(&t.0).unwrap();
        fs::write(t.0.join("config"), b"").unwrap();

        let target = Target::Host {
            host: "127.0.0.1".into(),
            port: Some(sshd.port),
            user: Some("hangar".into()),
        };
        let mut cmd = CommandBuilder::new("ssh");
        cmd.arg("-F");
        cmd.arg(t.0.join("config"));
        cmd.arg("-o");
        cmd.arg(format!("UserKnownHostsFile={}", t.0.join("kh").display()));
        cmd.args(["-o", "GlobalKnownHostsFile=/dev/null"]);
        cmd.args(ssh_args(&target, key.to_str(), Some(&control)));
        cmd.env_remove("SSH_AUTH_SOCK");

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            })
            .unwrap();
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let mut writer = pair.master.take_writer().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        let mut seen = String::new();
        let mut wait_for = |needle: &str| {
            let start = Instant::now();
            while !seen.contains(needle) {
                let left = Duration::from_secs(10).saturating_sub(start.elapsed());
                match rx.recv_timeout(left) {
                    Ok(b) => seen.push_str(&String::from_utf8_lossy(&b)),
                    Err(_) => panic!("no apareció {needle:?}: {seen}"),
                }
            }
        };

        wait_for("authenticity of host");
        writer.write_all(b"yes\n").unwrap();
        wait_for("Permanently added");
        let start = Instant::now();
        while fs::read_dir(&control).unwrap().next().is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "sin socket del maestro"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        child.kill().unwrap();
    }

    /// Cerrar la primera de dos pestañas al mismo servidor no corta la segunda (ADR-018). `cargo test -- --ignored dos_pestanas_contenedor`.
    #[test]
    #[ignore]
    fn dos_pestanas_contenedor() {
        use crate::core::process::ProcessManager;
        use crate::features::servers::sshd_fixture::{Sshd, keygen};
        use crate::features::terminal::session::Terminals;
        use portable_pty::{CommandBuilder, PtySize};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        use tauri::ipc::{Channel, InvokeResponseBody};

        let t = TempDir::new("dos");
        let key = keygen(&t.0, "id");
        let sshd = Sshd::start(&key.with_extension("pub"));
        fs::write(t.0.join("config"), b"").unwrap();
        fs::write(t.0.join("kh"), &sshd.scanned).unwrap();
        let control = control_dir(&t.0).unwrap();
        let target = Target::Host {
            host: "127.0.0.1".into(),
            port: Some(sshd.port),
            user: Some("hangar".into()),
        };
        let (pm, terms) = (ProcessManager::default(), Terminals::default());
        let open = || {
            let mut cmd = CommandBuilder::new("/usr/bin/ssh");
            cmd.arg("-F");
            cmd.arg(t.0.join("config"));
            cmd.arg("-o");
            cmd.arg(format!("UserKnownHostsFile={}", t.0.join("kh").display()));
            cmd.args(["-o", "GlobalKnownHostsFile=/dev/null"]);
            cmd.args(ssh_args(&target, key.to_str(), Some(&control)));
            cmd.env_remove("SSH_AUTH_SOCK");
            let out = Arc::new(Mutex::new(String::new()));
            let o = out.clone();
            let sink = Channel::new(move |b| {
                if let InvokeResponseBody::Raw(b) = b {
                    o.lock().unwrap().push_str(&String::from_utf8_lossy(&b));
                }
                Ok(())
            });
            let size = PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            };
            let id = terms.open("main", &pm, cmd, size, sink, |_| {}).unwrap();
            (id, out)
        };
        // El resultado calculado distingue la respuesta remota del eco de la tty.
        let responds = |(id, out): &(u32, Arc<Mutex<String>>), n: u32| {
            let cmd = format!("echo r-$(({n}*1000))\n");
            terms.write("main", *id, cmd.into_bytes()).unwrap();
            let start = Instant::now();
            while !out.lock().unwrap().contains(&format!("r-{n}000")) {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "sin respuesta {n}: {}",
                    out.lock().unwrap()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        };

        let first = open();
        responds(&first, 1);
        assert_eq!(fs::read_dir(&control).unwrap().count(), 1, "sin maestro");
        let second = open();
        responds(&second, 2);
        terms.close("main", first.0, &pm).unwrap();
        responds(&second, 3);
        terms.close("main", second.0, &pm).unwrap();
        assert_eq!(pm.len(), 0);
    }

    /// Host key distinta de la registrada: la terminal muestra el aviso, no abre sesión y
    /// no toca `known_hosts` (spec, sección 14). `cargo test -- --ignored host_key_cambiada_contenedor`.
    #[test]
    #[ignore]
    fn host_key_cambiada_contenedor() {
        use crate::core::process::ProcessManager;
        use crate::features::servers::sshd_fixture::{Sshd, keygen};
        use crate::features::terminal::session::Terminals;
        use portable_pty::{CommandBuilder, PtySize};
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::Duration;
        use tauri::ipc::{Channel, InvokeResponseBody};

        let t = TempDir::new("cambio");
        let key = keygen(&t.0, "id");
        let sshd = Sshd::start(&key.with_extension("pub"));
        let other = fs::read_to_string(keygen(&t.0, "otra").with_extension("pub")).unwrap();
        let known = format!("[127.0.0.1]:{} {other}", sshd.port);
        fs::write(t.0.join("kh"), &known).unwrap();
        fs::write(t.0.join("config"), b"").unwrap();
        let control = control_dir(&t.0).unwrap();
        let target = Target::Host {
            host: "127.0.0.1".into(),
            port: Some(sshd.port),
            user: Some("hangar".into()),
        };

        let mut cmd = CommandBuilder::new("/usr/bin/ssh");
        cmd.arg("-F");
        cmd.arg(t.0.join("config"));
        cmd.arg("-o");
        cmd.arg(format!("UserKnownHostsFile={}", t.0.join("kh").display()));
        cmd.args(["-o", "GlobalKnownHostsFile=/dev/null"]);
        cmd.args(ssh_args(&target, key.to_str(), Some(&control)));
        cmd.env_remove("SSH_AUTH_SOCK");

        let out = Arc::new(Mutex::new(String::new()));
        let o = out.clone();
        let sink = Channel::new(move |b| {
            if let InvokeResponseBody::Raw(b) = b {
                o.lock().unwrap().push_str(&String::from_utf8_lossy(&b));
            }
            Ok(())
        });
        let size = PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        };
        let (pm, terms) = (ProcessManager::default(), Terminals::default());
        let (tx, exited) = mpsc::channel();
        let id = terms
            .open("main", &pm, cmd, size, sink, move |id| {
                let _ = tx.send(id);
            })
            .unwrap();

        // Si la conexión siguiera adelante, el shell remoto quedaría abierto.
        let ended = exited.recv_timeout(Duration::from_secs(10));
        let out = out.lock().unwrap().clone();
        let _ = terms.close("main", id, &pm);
        assert!(ended.is_ok(), "la sesión no se bloqueó: {out}");
        assert!(out.contains("IDENTIFICATION HAS CHANGED"), "{out}");
        assert!(out.contains("Host key verification failed"), "{out}");
        assert_eq!(fs::read_to_string(t.0.join("kh")).unwrap(), known);
        assert_eq!(pm.len(), 0);
    }
}

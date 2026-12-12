//! Argumentos de la sesión `ssh` en el PTY: ControlMaster sin persistencia y
//! ServerAlive (spec 7.2, R4, R8). El `ssh` de la pestaña es el maestro.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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
            "ControlMaster=auto".to_owned(),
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
                "ControlMaster=auto",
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
}

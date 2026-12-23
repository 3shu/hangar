//! Comprobación de conectividad real (spec §7.1, R4): `ssh -o BatchMode=yes … exit`.
//! Prueba DNS, red, ProxyJump, `known_hosts` y autenticación sin interacción.

use std::io;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::ssh_config::target_args;
use super::store::Target;
use crate::core::process::run_limited;

/// Plazo total: `ConnectTimeout` cubre cada conexión, no un `ProxyCommand` o un
/// `Match exec` que se cuelgue.
pub const LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    Ok,
    /// Host nuevo: la primera conexión se hace en una terminal (R4).
    HostKeyUnknown,
    /// La host key no coincide con `known_hosts`: posible suplantación.
    HostKeyChanged,
    AuthFailed,
    Timeout,
    Refused,
    Unresolved,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReachResult {
    pub reach: Reach,
    /// Primera línea útil del stderr de ssh.
    pub detail: Option<String>,
    pub elapsed_ms: u32,
}

/// `ssh` no interactivo: falla en vez de preguntar por host keys o contraseñas.
pub fn check_args(t: &Target, key: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=5"]
        .map(str::to_owned)
        .into();
    a.extend(target_args(t, key));
    a.push("exit".into());
    a
}

pub fn classify(success: bool, stderr: &str) -> Reach {
    if success {
        return Reach::Ok;
    }
    let has = |s: &str| stderr.contains(s);
    if has("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        Reach::HostKeyChanged
    } else if has("Host key verification failed") {
        Reach::HostKeyUnknown
    } else if has("Permission denied") {
        Reach::AuthFailed
    } else if has("Could not resolve hostname") {
        Reach::Unresolved
    } else if has("Connection refused") {
        Reach::Refused
    } else if has("timed out") {
        Reach::Timeout
    } else {
        Reach::Other
    }
}

/// Lo que se conserva de stderr; el resto se drena y se descarta.
const STDERR_KEEP: u64 = 4096;

/// Ejecuta la comprobación con [`run_limited`]: sin terminal y con plazo total.
pub fn run(cmd: &mut Command, limit: Duration) -> io::Result<ReachResult> {
    let start = Instant::now();
    let out = run_limited(cmd, limit, STDERR_KEEP)?;
    let err = String::from_utf8_lossy(&out.stderr);
    let elapsed_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
    let detail = err
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('@') && !l.starts_with("Warning: Permanently"))
        .map(str::to_owned);
    let reach = match out.status {
        Some(s) => classify(s.success(), &err),
        None => Reach::Timeout,
    };
    Ok(ReachResult {
        reach,
        detail,
        elapsed_ms,
    })
}

/// Comprueba con el `ssh` del sistema y la configuración del usuario.
pub fn check(ssh: &Path, t: &Target, key: Option<&str>) -> io::Result<ReachResult> {
    run(Command::new(ssh).args(check_args(t, key)), LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::servers::sshd_fixture::{Sshd, keygen};
    use std::fs;
    use std::path::PathBuf;
    use std::time::Instant;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hangar-reach-{tag}-{}", std::process::id()));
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

    fn host(h: &str, port: Option<u16>, user: Option<&str>) -> Target {
        Target::Host {
            host: h.into(),
            port,
            user: user.map(Into::into),
        }
    }

    /// `ssh` aislado: sin la configuración, known_hosts ni agente del usuario.
    fn ssh(t: &TempDir) -> Option<Command> {
        let bin = crate::core::binaries::resolve("ssh", &[])?;
        let cfg = t.0.join("config");
        fs::write(&cfg, "").unwrap();
        let mut c = Command::new(bin);
        c.env_remove("SSH_AUTH_SOCK")
            .arg("-F")
            .arg(&cfg)
            .arg("-o")
            .arg(format!(
                "UserKnownHostsFile={}",
                t.0.join("known_hosts").display()
            ))
            .args(["-o", "GlobalKnownHostsFile=/dev/null"]);
        Some(c)
    }

    #[test]
    fn classify_mensajes() {
        use Reach::*;
        let cases = [
            (
                "ssh: Could not resolve hostname x: nodename nor servname provided",
                Unresolved,
            ),
            (
                "ssh: connect to host 127.0.0.1 port 1: Connection refused",
                Refused,
            ),
            (
                "ssh: connect to host 10.0.0.1 port 22: Operation timed out",
                Timeout,
            ),
            (
                "ssh: connect to host 10.0.0.1 port 22: Connection timed out",
                Timeout,
            ),
            ("Connection timed out during banner exchange", Timeout),
            ("Host key verification failed.", HostKeyUnknown),
            (
                "@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n\
                 Host key verification failed.",
                HostKeyChanged,
            ),
            (
                "hangar@127.0.0.1: Permission denied (publickey).",
                AuthFailed,
            ),
            (
                "kex_exchange_identification: read: Connection reset by peer",
                Other,
            ),
        ];
        for (err, want) in cases {
            assert_eq!(classify(false, err), want, "{err}");
        }
        assert_eq!(classify(true, "Warning: Permanently added 'x'"), Ok);
    }

    #[test]
    fn check_args_con_llave() {
        assert_eq!(
            check_args(&host("h", Some(2222), Some("u")), Some("/k")),
            [
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=5",
                "-i",
                "/k",
                "-o",
                "IdentitiesOnly=yes",
                "-p",
                "2222",
                "-l",
                "u",
                "--",
                "h",
                "exit"
            ]
        );
    }

    #[test]
    fn real_rechazada_y_no_resuelta() {
        let t = TempDir::new("red");
        let Some(mut c) = ssh(&t) else { return };
        let r = run(
            c.args(check_args(&host("127.0.0.1", Some(1), None), None)),
            LIMIT,
        )
        .unwrap();
        assert_eq!(r.reach, Reach::Refused, "{r:?}");
        assert!(r.detail.unwrap().contains("Connection refused"));
        let mut c = ssh(&t).unwrap();
        let r = run(
            c.args(check_args(&host("nope.invalid", None, None), None)),
            LIMIT,
        )
        .unwrap();
        assert_eq!(r.reach, Reach::Unresolved, "{r:?}");
    }

    #[test]
    fn plazo_total_mata_el_grupo() {
        let t = TempDir::new("plazo");
        let Some(mut c) = ssh(&t) else { return };
        c.args(["-o", "ProxyCommand=sleep 37"]);
        let start = Instant::now();
        let r = run(
            c.args(check_args(&host("h", None, None), None)),
            Duration::from_secs(1),
        )
        .unwrap();
        assert_eq!(r.reach, Reach::Timeout);
        assert!(start.elapsed() < Duration::from_secs(3));
        let left = Command::new("pgrep")
            .args(["-f", "sleep 37"])
            .status()
            .unwrap();
        assert!(!left.success(), "el ProxyCommand quedó huérfano");
    }

    #[test]
    fn hijo_en_segundo_plano_no_alarga_la_comprobacion() {
        let t = TempDir::new("fondo");
        let Some(mut c) = ssh(&t) else { return };
        // El ProxyCommand sale pero deja un hijo con el stderr de ssh abierto; ssh
        // termina por su ConnectTimeout (5 s) y la lectura no debe esperar al hijo.
        c.args(["-o", "ProxyCommand=sleep 39 & exit 1"]);
        let start = Instant::now();
        let r = run(
            c.args(check_args(&host("h", None, None), None)),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{:?}",
            start.elapsed()
        );
        assert_ne!(r.reach, Reach::Ok);
        let left = Command::new("pgrep")
            .args(["-f", "sleep 39"])
            .status()
            .unwrap();
        assert!(!left.success(), "el hijo quedó vivo");
    }

    #[test]
    fn stderr_enorme_no_bloquea() {
        let t = TempDir::new("verboso");
        let Some(mut c) = ssh(&t) else { return };
        c.args(["-o", "ProxyCommand=head -c 300000 /dev/zero >&2; exit 1"]);
        let start = Instant::now();
        let r = run(
            c.args(check_args(&host("h", None, None), None)),
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "{:?}",
            start.elapsed()
        );
        assert_ne!(r.reach, Reach::Timeout);
    }

    /// Contra un `sshd` real en Docker: `cargo test -- --ignored contenedor_sshd`.
    #[test]
    #[ignore]
    fn contenedor_sshd() {
        let t = TempDir::new("sshd");
        let good = keygen(&t.0, "good");
        let bad = keygen(&t.0, "bad");
        let sshd = Sshd::start(&good.with_extension("pub"));
        let (port, scanned) = (sshd.port, sshd.scanned.clone());

        let target = host("127.0.0.1", Some(port), Some("hangar"));
        let check = |key: &Path| {
            let mut c = ssh(&t).unwrap();
            run(c.args(check_args(&target, key.to_str())), LIMIT).unwrap()
        };
        let r = check(&good);
        assert_eq!(r.reach, Reach::HostKeyUnknown, "{r:?}");

        fs::write(t.0.join("known_hosts"), &scanned).unwrap();
        let r = check(&good);
        assert_eq!(r.reach, Reach::Ok, "{r:?}");
        let r = check(&bad);
        assert_eq!(r.reach, Reach::AuthFailed, "{r:?}");

        // Otra host key registrada para el mismo servidor: se bloquea y se informa.
        let other = fs::read_to_string(bad.with_extension("pub")).unwrap();
        fs::write(
            t.0.join("known_hosts"),
            format!("[127.0.0.1]:{port} {other}"),
        )
        .unwrap();
        let r = check(&good);
        assert_eq!(r.reach, Reach::HostKeyChanged, "{r:?}");
    }
}

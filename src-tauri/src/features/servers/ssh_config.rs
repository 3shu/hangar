//! Configuración efectiva de un servidor con `ssh -G` (spec 7.1): con alias no se
//! copia nada de `~/.ssh/config` a la base; se le pregunta a OpenSSH cada vez.

use std::path::Path;
use std::process::Command;

use serde::Serialize;

use super::store::Target;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveConfig {
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub identity_files: Vec<String>,
    pub proxy_jump: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SshConfigError {
    #[error("no se encontró ssh")]
    NoBinary,
    #[error("no se pudo ejecutar ssh: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("ssh -G falló: {0}")]
    Failed(String),
}

/// Argumentos de `ssh -G` para el destino. El destino va tras `--` y ya viene
/// validado (sin `-` inicial): nunca se interpreta como opción. Con llave (ruta
/// absoluta), solo esa: `IdentitiesOnly` evita "too many authentication failures".
pub fn args(t: &Target, key: Option<&str>) -> Vec<String> {
    let mut a = vec!["-G".to_owned()];
    a.extend(target_args(t, key));
    a
}

/// Llave, puerto, usuario y destino; común a `ssh -G` y a la comprobación.
pub fn target_args(t: &Target, key: Option<&str>) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(k) = key {
        a.extend(["-i", k, "-o", "IdentitiesOnly=yes"].map(str::to_owned));
    }
    let dest = match t {
        Target::Alias { alias } => alias,
        Target::Host { host, port, user } => {
            if let Some(p) = port {
                a.extend(["-p".to_owned(), p.to_string()]);
            }
            if let Some(u) = user {
                a.extend(["-l".to_owned(), u.clone()]);
            }
            host
        }
    };
    a.extend(["--".to_owned(), dest.clone()]);
    a
}

// ponytail: sin timeout; `ssh -G` no conecta. Un `Match exec` lento en la
// configuración del usuario bloquearía; añadir timeout si llega a pasar.
pub fn effective(
    ssh: &Path,
    t: &Target,
    key: Option<&str>,
) -> Result<EffectiveConfig, SshConfigError> {
    run(Command::new(ssh).args(args(t, key)))
}

fn run(cmd: &mut Command) -> Result<EffectiveConfig, SshConfigError> {
    let out = cmd.output()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().next().unwrap_or_default().trim().to_owned();
        return Err(SshConfigError::Failed(line));
    }
    parse(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| SshConfigError::Failed("salida inesperada".into()))
}

/// `ssh -G` imprime `clave valor` por línea, con las claves en minúsculas.
fn parse(out: &str) -> Option<EffectiveConfig> {
    let (mut hostname, mut user, mut port) = (None, None, None);
    let (mut identity_files, mut proxy_jump) = (Vec::new(), None);
    for line in out.lines() {
        let Some((k, v)) = line.split_once(' ') else {
            continue;
        };
        let v = v.to_owned();
        match k {
            "hostname" => hostname = Some(v),
            "user" => user = Some(v),
            "port" => port = v.parse().ok(),
            "identityfile" => identity_files.push(v),
            "proxyjump" if v != "none" => proxy_jump = Some(v),
            _ => {}
        }
    }
    Some(EffectiveConfig {
        hostname: hostname?,
        user: user?,
        port: port?,
        identity_files,
        proxy_jump,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_de_alias_y_host() {
        let a = Target::Alias {
            alias: "web".into(),
        };
        assert_eq!(args(&a, None), ["-G", "--", "web"]);
        let h = Target::Host {
            host: "10.0.0.5".into(),
            port: Some(2222),
            user: Some("deploy".into()),
        };
        assert_eq!(
            args(&h, None),
            ["-G", "-p", "2222", "-l", "deploy", "--", "10.0.0.5"]
        );
    }

    #[test]
    fn args_con_llave() {
        let a = Target::Alias {
            alias: "web".into(),
        };
        assert_eq!(
            args(&a, Some("/k/a b.pem")),
            [
                "-G",
                "-i",
                "/k/a b.pem",
                "-o",
                "IdentitiesOnly=yes",
                "--",
                "web"
            ]
        );
    }

    #[test]
    fn parse_salida() {
        let out = "user deploy\nhostname 10.0.0.5\nport 2200\naddkeystoagent false\n\
                   identityfile ~/.ssh/id_rsa\nidentityfile ~/.ssh/id_ed25519\n\
                   proxyjump bastion\nserveraliveinterval 0\n";
        assert_eq!(
            parse(out).unwrap(),
            EffectiveConfig {
                hostname: "10.0.0.5".into(),
                user: "deploy".into(),
                port: 2200,
                identity_files: vec!["~/.ssh/id_rsa".into(), "~/.ssh/id_ed25519".into()],
                proxy_jump: Some("bastion".into()),
            }
        );
        assert!(parse("user a\nport 22\n").is_none(), "sin hostname");
    }

    /// Contra el `ssh` real con una configuración de prueba (`-F`), no la del usuario.
    #[test]
    fn coincide_con_ssh_real() {
        let Some(ssh) = crate::core::binaries::resolve("ssh", &[]) else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("hangar-sshg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("config");
        std::fs::write(
            &cfg,
            "Host web\n  HostName 10.0.0.5\n  User deploy\n  Port 2200\n  ProxyJump bastion\n",
        )
        .unwrap();
        let g = |t: Target| run(Command::new(&ssh).arg("-F").arg(&cfg).args(args(&t, None)));

        let w = g(Target::Alias {
            alias: "web".into(),
        })
        .unwrap();
        assert_eq!(
            (w.hostname.as_str(), w.user.as_str(), w.port),
            ("10.0.0.5", "deploy", 2200)
        );
        assert_eq!(w.proxy_jump.as_deref(), Some("bastion"));

        let h = g(Target::Host {
            host: "db.example.com".into(),
            port: Some(5022),
            user: Some("ana".into()),
        })
        .unwrap();
        assert_eq!(
            (h.hostname.as_str(), h.user.as_str(), h.port),
            ("db.example.com", "ana", 5022)
        );
        assert_eq!(h.proxy_jump, None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Funciones puras del túnel: argumentos de `ssh`, clasificación de fallos y espera.

use std::net::TcpListener;
use std::time::Duration;

use super::store::{TunnelInput, TunnelKind};
use crate::features::servers::reach::{Reach, classify};
use crate::features::servers::ssh_config::target_args;
use crate::features::servers::store::Target;

/// Sin terminal (`BatchMode`), fallo inmediato si el reenvío no se puede abrir,
/// conexión muerta detectada en ≤ 45 s y nunca colgado de un `ControlMaster`.
/// `VERBOSE` para ver `Authenticated to` en stderr. `StrictHostKeyChecking` no se toca.
const FIXED: [&str; 15] = [
    "-N",
    "-o",
    "BatchMode=yes",
    "-o",
    "ExitOnForwardFailure=yes",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
    "-o",
    "ControlMaster=no",
    "-o",
    "ControlPath=none",
    "-o",
    "LogLevel=VERBOSE",
];

pub fn tunnel_args(t: &TunnelInput, target: &Target, key: Option<&str>) -> Vec<String> {
    let mut a: Vec<String> = FIXED.map(str::to_owned).into();
    let (flag, spec) = forward_arg(t);
    a.extend([flag.to_owned(), spec]);
    a.extend(target_args(target, key));
    a
}

/// `-L`/`-D` siempre en loopback local: nunca se expone un puerto a la red.
pub fn forward_arg(t: &TunnelInput) -> (&'static str, String) {
    let dest = || {
        let h = t.target_host.as_deref().unwrap_or_default();
        let p = t.target_port.unwrap_or_default();
        if h.contains(':') {
            format!("[{h}]:{p}") // IPv6: sin corchetes ssh parte mal la dirección
        } else {
            format!("{h}:{p}")
        }
    };
    let l = t.listen_port;
    match t.kind {
        TunnelKind::Local => ("-L", format!("127.0.0.1:{l}:{}", dest())),
        TunnelKind::Remote => ("-R", format!("{l}:{}", dest())),
        TunnelKind::Dynamic => ("-D", format!("127.0.0.1:{l}")),
    }
}

/// Fallos que reintentar no arregla: host key, autenticación, puerto ocupado.
pub fn fatal(stderr: &str) -> bool {
    matches!(
        classify(false, stderr),
        Reach::HostKeyUnknown | Reach::HostKeyChanged | Reach::AuthFailed
    ) || [
        "Address already in use",
        "forwarding failed",
        "Could not request local forwarding",
    ]
    .iter()
    .any(|s| stderr.contains(s))
}

/// Última línea no vacía, recortada a 300 caracteres.
pub fn detail(stderr: &str) -> String {
    let line = stderr
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .unwrap_or_default();
    line.chars().take(300).collect()
}

/// `min(2^(n-1), 60)` s para el intento `n ≥ 1`.
pub fn backoff(attempt: u32) -> Duration {
    let exp = attempt.saturating_sub(1).min(6); // 2^6 = 64 > 60
    Duration::from_secs((1u64 << exp).min(60))
}

pub fn port_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(kind: TunnelKind, listen: u16, host: Option<&str>, port: Option<u16>) -> TunnelInput {
        TunnelInput {
            server_id: 1,
            name: "t".into(),
            kind,
            listen_port: listen,
            target_host: host.map(Into::into),
            target_port: port,
        }
    }

    fn alias() -> Target {
        Target::Alias { alias: "db".into() }
    }

    fn has_pair(a: &[String], x: &str, y: &str) -> bool {
        a.windows(2).any(|w| w[0] == x && w[1] == y)
    }

    #[test]
    fn args_local() {
        let a = tunnel_args(
            &t(TunnelKind::Local, 15432, Some("localhost"), Some(5432)),
            &alias(),
            None,
        );
        assert_eq!(&a[..FIXED.len()], FIXED);
        assert_eq!(
            &a[FIXED.len()..FIXED.len() + 2],
            ["-L", "127.0.0.1:15432:localhost:5432"]
        );
        assert_eq!(&a[a.len() - 2..], ["--", "db"]);
    }

    #[test]
    fn args_dynamic() {
        let a = tunnel_args(&t(TunnelKind::Dynamic, 1080, None, None), &alias(), None);
        assert!(has_pair(&a, "-D", "127.0.0.1:1080"), "{a:?}");
    }

    #[test]
    fn args_remote() {
        let a = tunnel_args(
            &t(TunnelKind::Remote, 9000, Some("localhost"), Some(3000)),
            &alias(),
            None,
        );
        assert!(has_pair(&a, "-R", "9000:localhost:3000"), "{a:?}");
    }

    #[test]
    fn args_ipv6_entre_corchetes() {
        let (_, s) = forward_arg(&t(TunnelKind::Local, 15432, Some("::1"), Some(5432)));
        assert_eq!(s, "127.0.0.1:15432:[::1]:5432");
    }

    #[test]
    fn args_sin_strict_ni_agente() {
        let a = tunnel_args(
            &t(TunnelKind::Local, 15432, Some("db"), Some(5432)),
            &alias(),
            Some("/k/a"),
        );
        assert!(
            a.iter()
                .all(|x| !x.contains("StrictHostKeyChecking") && x != "-A"),
            "{a:?}"
        );
    }

    #[test]
    fn fatal_casos() {
        for s in [
            "Permission denied (publickey).",
            "Host key verification failed.",
            "bind [127.0.0.1]:15432: Address already in use",
            "Error: remote port forwarding failed for listen port 9000",
        ] {
            assert!(fatal(s), "{s}");
        }
        for s in ["Connection refused", "Connection timed out", ""] {
            assert!(!fatal(s), "{s}");
        }
    }

    #[test]
    fn detail_ultima_linea() {
        assert_eq!(detail("a\nb\n\n"), "b");
        assert_eq!(detail(""), "");
    }

    #[test]
    fn backoff_tabla() {
        let s = |n| backoff(n).as_secs();
        assert_eq!([s(1), s(2), s(3), s(7), s(30)], [1, 2, 4, 60, 60]);
    }

    #[test]
    fn port_free_detecta_ocupado() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(!port_free(l.local_addr().unwrap().port()));
    }
}

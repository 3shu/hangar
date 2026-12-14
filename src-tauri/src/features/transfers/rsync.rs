//! Funciones puras de rsync (ADR-007): versión, argumentos y progreso.

use std::path::Path;

use serde::Serialize;

pub use super::store::Direction;
use crate::features::servers::store::Target;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RsyncError {
    #[error("se necesita rsync 3.1 o posterior; instálalo con `brew install rsync`")]
    Unsupported,
    #[error("la ruta local debe ser absoluta")]
    LocalNotAbsolute,
    #[error("falta la ruta remota")]
    RemoteEmpty,
    #[error("no se admiten comillas simples en {0}")]
    Quote(&'static str),
    #[error("la ruta {0} tiene caracteres de control o supera 4096 bytes")]
    BadPath(&'static str),
}

/// Un `\0` haría fallar el spawn con un error opaco y un salto de línea ensucia el
/// historial y los logs.
fn check_path(p: &str, what: &'static str) -> Result<(), RsyncError> {
    if p.len() > 4096 || p.chars().any(char::is_control) {
        return Err(RsyncError::BadPath(what));
    }
    Ok(())
}

/// `rsync  version 3.5.2  protocol version 33` → Ok; `openrsync` o < 3.1 → error.
pub fn check_version(first_line: &str) -> Result<(), RsyncError> {
    let mut w = first_line.split_whitespace();
    let ok = w.next() == Some("rsync")
        && w.next() == Some("version")
        && w.next().is_some_and(|v| {
            let mut n = v.split('.').map(|x| x.parse::<u32>().ok());
            matches!((n.next(), n.next()), (Some(Some(a)), Some(Some(b))) if (a, b) >= (3, 1))
        });
    ok.then_some(()).ok_or(RsyncError::Unsupported)
}

const FIXED: [&str; 6] = [
    "-a",
    "--partial",
    "-s",
    "--info=progress2",
    "--no-inc-recursive",
    "--outbuf=L",
];

/// Argumentos de rsync. `control`: carpeta del ControlMaster de la terminal; se
/// usa su conexión si existe, sin crear un maestro.
pub fn rsync_args(
    ssh: &Path,
    target: &Target,
    key: Option<&str>,
    control: Option<&Path>,
    dir: Direction,
    local: &str,
    remote: &str,
) -> Result<Vec<String>, RsyncError> {
    if !local.starts_with('/') {
        return Err(RsyncError::LocalNotAbsolute);
    }
    if remote.is_empty() {
        return Err(RsyncError::RemoteEmpty);
    }
    check_path(local, "local")?;
    check_path(remote, "remota")?;
    let mut a: Vec<String> = FIXED.map(str::to_owned).into();
    a.extend(["-e".to_owned(), ssh_command(ssh, target, key, control)?]);
    let remote = format!("{}:{remote}", host(target));
    let (src, dst) = match dir {
        Direction::Upload => (local.to_owned(), remote),
        Direction::Download => (remote, local.to_owned()),
    };
    a.extend(["--".to_owned(), src, dst]);
    Ok(a)
}

fn host(t: &Target) -> String {
    match t {
        Target::Alias { alias } => alias.clone(),
        Target::Host { host, .. } if host.contains(':') => format!("[{host}]"),
        Target::Host { host, .. } => host.clone(),
    }
}

/// Cadena de `-e`: rsync la divide por espacios respetando comillas simples.
fn ssh_command(
    ssh: &Path,
    t: &Target,
    key: Option<&str>,
    control: Option<&Path>,
) -> Result<String, RsyncError> {
    let mut a: Vec<(String, &'static str)> = vec![(ssh.display().to_string(), "ssh")];
    let mut opt = |v: String, what| a.extend([("-o".to_owned(), ""), (v, what)]);
    opt("BatchMode=yes".into(), "");
    opt("ConnectTimeout=10".into(), "");
    opt("ServerAliveInterval=15".into(), "");
    opt("ServerAliveCountMax=3".into(), "");
    opt("ControlMaster=no".into(), "");
    opt(
        match control {
            Some(d) => format!("ControlPath={}/%C", d.display()),
            None => "ControlPath=none".into(),
        },
        "ControlPath",
    );
    if let Some(k) = key {
        a.extend([("-i".to_owned(), ""), (k.to_owned(), "la ruta de la llave")]);
        a.extend([("-o".to_owned(), ""), ("IdentitiesOnly=yes".to_owned(), "")]);
    }
    if let Target::Host { port, user, .. } = t {
        if let Some(p) = port {
            a.extend([("-p".to_owned(), ""), (p.to_string(), "")]);
        }
        if let Some(u) = user {
            a.extend([("-l".to_owned(), ""), (u.clone(), "el usuario")]);
        }
    }
    a.iter()
        .map(|(v, what)| {
            if v.contains('\'') {
                Err(RsyncError::Quote(what))
            } else {
                Ok(format!("'{v}'"))
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|v| v.join(" "))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    #[specta(type = u32)] // `number` en TS: exacto hasta 2^53
    pub bytes: u64,
    pub percent: u8,
    pub rate: String,
    pub eta: String,
}

/// Una línea de `--info=progress2` (separar stdout por `\r` y `\n`):
/// `  1,234,567  45%   12.34MB/s    0:00:12 (xfr#3, to-chk=10/20)`.
pub fn parse_progress(line: &str) -> Option<Progress> {
    let mut w = line.split_whitespace();
    let bytes = w.next()?;
    if !bytes.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    // Separador de miles según el locale: `,`, `.` o ninguno.
    let bytes = bytes
        .chars()
        .filter(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()?;
    let percent = w.next()?.strip_suffix('%')?.parse().ok()?;
    let rate = w.next()?.to_owned();
    let eta = w.next()?.to_owned();
    Some(Progress {
        bytes,
        percent,
        rate,
        eta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH: &str = "/usr/bin/ssh";

    fn host(port: Option<u16>, user: Option<&str>) -> Target {
        Target::Host {
            host: "10.0.0.5".into(),
            port,
            user: user.map(Into::into),
        }
    }

    fn args(t: &Target, key: Option<&str>, dir: Direction, l: &str, r: &str) -> Vec<String> {
        rsync_args(
            Path::new(SSH),
            t,
            key,
            Some(Path::new("/tmp/hcm-501")),
            dir,
            l,
            r,
        )
        .unwrap()
    }

    #[test]
    fn version() {
        for ok in [
            "rsync  version 3.5.2  protocol version 33",
            "rsync  version 3.1.0  protocol version 31",
        ] {
            assert_eq!(check_version(ok), Ok(()), "{ok}");
        }
        for bad in [
            "openrsync: protocol version 29",
            "rsync  version 2.6.9  protocol version 29",
            "rsync  version 3.0.9  protocol version 30",
            "",
        ] {
            assert_eq!(check_version(bad), Err(RsyncError::Unsupported), "{bad}");
        }
    }

    #[test]
    fn upload_con_host_puerto_usuario_y_llave() {
        let a = args(
            &host(Some(2222), Some("deploy")),
            Some("/Users/me/My Keys/a.pem"),
            Direction::Upload,
            "/Users/me/dist/",
            "/var/www/app",
        );
        assert_eq!(&a[..FIXED.len()], FIXED);
        assert_eq!(a[FIXED.len()], "-e");
        assert_eq!(
            a[FIXED.len() + 1],
            "'/usr/bin/ssh' '-o' 'BatchMode=yes' '-o' 'ConnectTimeout=10' '-o' 'ServerAliveInterval=15' \
             '-o' 'ServerAliveCountMax=3' '-o' 'ControlMaster=no' \
             '-o' 'ControlPath=/tmp/hcm-501/%C' '-i' '/Users/me/My Keys/a.pem' \
             '-o' 'IdentitiesOnly=yes' '-p' '2222' '-l' 'deploy'"
        );
        assert_eq!(
            &a[a.len() - 3..],
            ["--", "/Users/me/dist/", "10.0.0.5:/var/www/app"]
        );
    }

    #[test]
    fn download_alias_e_ipv6() {
        let a = args(
            &Target::Alias { alias: "db".into() },
            None,
            Direction::Download,
            "/tmp/x",
            "backups/dump.sql",
        );
        assert_eq!(&a[a.len() - 3..], ["--", "db:backups/dump.sql", "/tmp/x"]);
        let t = Target::Host {
            host: "::1".into(),
            port: None,
            user: None,
        };
        let a = args(&t, None, Direction::Download, "/tmp/x", "f");
        assert_eq!(a[a.len() - 2], "[::1]:f");
    }

    #[test]
    fn sin_control_ni_strict_ni_delete() {
        let a = rsync_args(
            Path::new(SSH),
            &host(None, None),
            None,
            None,
            Direction::Upload,
            "/a",
            "b",
        )
        .unwrap();
        let all = a.join(" ");
        assert!(all.contains("'ControlPath=none'"), "{all}");
        assert!(
            !all.contains("StrictHostKeyChecking") && !all.contains("--delete"),
            "{all}"
        );
    }

    #[test]
    fn rechaza_rutas_y_comillas() {
        let t = host(None, None);
        let r = |key, l, r| rsync_args(Path::new(SSH), &t, key, None, Direction::Upload, l, r);
        assert_eq!(r(None, "rel/a", "b"), Err(RsyncError::LocalNotAbsolute));
        assert_eq!(r(None, "host:/a", "b"), Err(RsyncError::LocalNotAbsolute));
        assert_eq!(r(None, "/a", ""), Err(RsyncError::RemoteEmpty));
        assert_eq!(r(None, "/a\0b", "b"), Err(RsyncError::BadPath("local")));
        assert_eq!(r(None, "/a", "b\nc"), Err(RsyncError::BadPath("remota")));
        let long = "x".repeat(4097);
        let r =
            |key, l, r: &str| rsync_args(Path::new(SSH), &t, key, None, Direction::Upload, l, r);
        assert_eq!(r(None, "/a", &long), Err(RsyncError::BadPath("remota")));
        assert_eq!(
            r(Some("/k/it's.pem"), "/a", "b"),
            Err(RsyncError::Quote("la ruta de la llave"))
        );
    }

    #[test]
    fn progreso() {
        assert_eq!(
            parse_progress("      1,234,567  45%   12.34MB/s    0:00:12 (xfr#3, to-chk=10/20)"),
            Some(Progress {
                bytes: 1_234_567,
                percent: 45,
                rate: "12.34MB/s".into(),
                eta: "0:00:12".into(),
            })
        );
        assert_eq!(
            parse_progress("  1.234.567 100%  1,00MB/s 0:00:01").map(|p| (p.bytes, p.percent)),
            Some((1_234_567, 100))
        );
        // Salida real de rsync 3.5.2: sufijo `B` en los bytes.
        assert_eq!(
            parse_progress("     52,428,800B  99%   20.4MB/s    0:00:02 (xfr#1, to-chk=1/3)")
                .map(|p| (p.bytes, p.percent)),
            Some((52_428_800, 99))
        );
        for no in ["", "sending incremental file list", "dist/app.js", "12 abc"] {
            assert_eq!(parse_progress(no), None, "{no}");
        }
    }
}

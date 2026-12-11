//! BinaryResolver (R2): una app lanzada desde Finder no tiene Homebrew en el PATH,
//! así que los binarios del sistema se buscan en rutas explícitas.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Orden de búsqueda tras las rutas del usuario: Homebrew primero, como en una
/// shell típica (rsync 3.x de Homebrew antes que el del sistema, R3). Homebrew
/// instala `openvpn` en `sbin` (ADR-001).
pub const DEFAULT_DIRS: [&str; 5] = [
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/usr/bin",
];

/// Primer ejecutable `name` en `user_dirs` y luego en [`DEFAULT_DIRS`].
pub fn resolve(name: &str, user_dirs: &[PathBuf]) -> Option<PathBuf> {
    let defaults = DEFAULT_DIRS.iter().map(PathBuf::from);
    resolve_in(name, user_dirs.iter().cloned().chain(defaults))
}

fn resolve_in(name: &str, dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return None;
    }
    dirs.into_iter()
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Primera línea no vacía de `<bin> --version` (`-V` para ssh, que escribe en stderr).
// ponytail: sin timeout; los binarios conocidos responden al instante. Añadirlo si
// alguna ruta configurada por el usuario resulta colgarse.
pub fn version(bin: &Path) -> Option<String> {
    let flag = if bin.file_name()? == "ssh" {
        "-V"
    } else {
        "--version"
    };
    let out = Command::new(bin).arg(flag).output().ok()?;
    [out.stdout, out.stderr]
        .iter()
        .flat_map(|b| {
            String::from_utf8_lossy(b)
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .map(|l| l.trim().to_owned())
        .find(|l| !l.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Directorio temporal único que se borra al salir del ámbito.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hangar-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn file(&self, sub: &str, name: &str, body: &str, mode: u32) -> PathBuf {
            let dir = self.0.join(sub);
            fs::create_dir_all(&dir).unwrap();
            let p = dir.join(name);
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
            p
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn respeta_el_orden_de_los_directorios() {
        let t = TempDir::new("order");
        t.file("a", "tool", "", 0o755);
        let b = t.file("b", "tool", "", 0o755);
        let got = resolve_in("tool", [t.0.join("b"), t.0.join("a")]);
        assert_eq!(got, Some(b));
    }

    #[test]
    fn salta_no_ejecutables_y_directorios() {
        let t = TempDir::new("skip");
        t.file("a", "tool", "", 0o644);
        fs::create_dir_all(t.0.join("b/tool")).unwrap();
        let c = t.file("c", "tool", "", 0o755);
        let got = resolve_in("tool", ["a", "b", "c"].map(|d| t.0.join(d)));
        assert_eq!(got, Some(c));
    }

    #[test]
    fn ausente_o_nombre_invalido_es_none() {
        let t = TempDir::new("none");
        t.file("a", "tool", "", 0o755);
        for name in ["otro", "", "/bin/sh", "../a/tool", ".."] {
            assert_eq!(resolve_in(name, [t.0.join("a")]), None, "{name:?}");
        }
    }

    #[test]
    fn resuelve_ssh_del_sistema() {
        assert_eq!(resolve("ssh", &[]), Some(PathBuf::from("/usr/bin/ssh")));
    }

    #[test]
    fn version_lee_stderr_con_dash_v_para_ssh() {
        let t = TempDir::new("ver");
        let ssh = t.file(
            "a",
            "ssh",
            "#!/bin/sh\n[ \"$1\" = -V ] && echo 'OpenSSH_9.9p1, LibreSSL' >&2\n",
            0o755,
        );
        assert_eq!(version(&ssh).as_deref(), Some("OpenSSH_9.9p1, LibreSSL"));
        let git = t.file(
            "a",
            "git",
            "#!/bin/sh\necho\necho 'git version 2.50.1'\n",
            0o755,
        );
        assert_eq!(version(&git).as_deref(), Some("git version 2.50.1"));
    }
}

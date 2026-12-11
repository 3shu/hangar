//! Entorno explícito del PTY (R2): no depender del entorno mínimo de una app GUI.

use std::ffi::CStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::core::binaries::DEFAULT_DIRS;

/// Variables que se fijan sobre el entorno heredado. `lang` es el `LANG` actual.
pub fn pty_env(lang: Option<&str>) -> Vec<(&'static str, String)> {
    let lang = match lang {
        Some(l) if l.to_ascii_lowercase().replace('-', "").contains("utf8") => l.to_owned(),
        _ => "en_US.UTF-8".to_owned(),
    };
    let path = DEFAULT_DIRS
        .iter()
        .chain(&["/bin", "/usr/sbin", "/sbin"])
        .copied()
        .collect::<Vec<_>>()
        .join(":");
    vec![
        ("TERM", "xterm-256color".to_owned()),
        ("COLORTERM", "truecolor".to_owned()),
        ("LANG", lang),
        ("PATH", path),
    ]
}

/// Shell de login del usuario: passwd, luego `$SHELL`, luego `/bin/zsh`.
/// Se lanza con `-l` (zsh, bash y fish lo aceptan).
pub fn login_shell() -> PathBuf {
    passwd_shell()
        .or_else(|| std::env::var_os("SHELL").map(PathBuf::from))
        .filter(|p| usable(p))
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"))
}

fn usable(p: &Path) -> bool {
    p.is_absolute()
        && std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn passwd_shell() -> Option<PathBuf> {
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buf = vec![0 as libc::c_char; 4096];
    let mut res: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: getpwuid_r (reentrante) escribe en `pwd` y `buf`, ambos vivos y del
    // tamaño indicado; solo se lee `pwd` si `res` apunta a él.
    let rc = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            pwd.as_mut_ptr(),
            buf.as_mut_ptr(),
            buf.len(),
            &mut res,
        )
    };
    if rc != 0 || res.is_null() {
        return None;
    }
    // SAFETY: inicializado por getpwuid_r; pw_shell apunta dentro de `buf`.
    let shell = unsafe { (*res).pw_shell };
    if shell.is_null() {
        return None;
    }
    // SAFETY: cadena C terminada en nul dentro de `buf`, que sigue vivo.
    let s = unsafe { CStr::from_ptr(shell) }.to_str().ok()?;
    Some(PathBuf::from(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get<'a>(env: &'a [(&str, String)], k: &str) -> &'a str {
        &env.iter().find(|(n, _)| *n == k).unwrap().1
    }

    #[test]
    fn variables_de_terminal() {
        let env = pty_env(None);
        assert_eq!(get(&env, "TERM"), "xterm-256color");
        assert_eq!(get(&env, "COLORTERM"), "truecolor");
        assert!(get(&env, "PATH").starts_with("/opt/homebrew/bin:"));
    }

    #[test]
    fn lang_utf8_se_conserva_y_si_no_se_sustituye() {
        for (inp, out) in [
            (Some("es_CR.UTF-8"), "es_CR.UTF-8"),
            (Some("de_DE.utf8"), "de_DE.utf8"),
            (Some("C"), "en_US.UTF-8"),
            (Some("en_US.ISO8859-1"), "en_US.UTF-8"),
            (None, "en_US.UTF-8"),
        ] {
            assert_eq!(get(&pty_env(inp), "LANG"), out, "{inp:?}");
        }
    }

    #[test]
    fn login_shell_es_un_ejecutable_absoluto() {
        let sh = login_shell();
        assert!(usable(&sh), "{sh:?}");
        assert_eq!(passwd_shell().as_deref().map(usable), Some(true));
    }
}

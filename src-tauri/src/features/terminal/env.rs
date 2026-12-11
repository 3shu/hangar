//! Entorno explícito del PTY (R2): no depender del entorno mínimo de una app GUI.

use std::ffi::CStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::core::binaries::DEFAULT_DIRS;

pub const LOCALE_DIR: &str = "/usr/share/locale";

/// `LANG` del PTY (ADR-009): el heredado si es UTF-8; si no, el locale del sistema
/// (`en_CR@rg=…` → `en_CR.UTF-8`) solo si existe en `locale_dir`; si no, `en_US.UTF-8`.
pub fn pty_lang(inherited: Option<&str>, system_locale: &str, locale_dir: &Path) -> String {
    if let Some(l) = inherited.filter(|l| l.to_ascii_lowercase().replace('-', "").contains("utf8"))
    {
        return l.to_owned();
    }
    let base = system_locale.split('@').next().unwrap_or_default();
    let candidate = format!("{base}.UTF-8");
    if !base.is_empty() && !base.contains('/') && locale_dir.join(&candidate).exists() {
        return candidate;
    }
    "en_US.UTF-8".to_owned()
}

/// Variables que se fijan sobre el entorno heredado.
pub fn pty_env(lang: String) -> Vec<(&'static str, String)> {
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
        let env = pty_env("en_US.UTF-8".into());
        assert_eq!(get(&env, "TERM"), "xterm-256color");
        assert_eq!(get(&env, "COLORTERM"), "truecolor");
        assert!(get(&env, "PATH").starts_with("/opt/homebrew/bin:"));
    }

    #[test]
    fn lang_heredado_luego_sistema_si_existe_luego_en_us() {
        let dir = Path::new(LOCALE_DIR);
        for (inherited, system, want) in [
            (Some("de_DE.utf8"), "es_CR", "de_DE.utf8"),
            (Some("es_CR.UTF-8"), "en_US", "es_CR.UTF-8"),
            (Some("C"), "es_CR", "es_CR.UTF-8"),
            (None, "es_CR@rg=uszzzz", "es_CR.UTF-8"),
            (Some("en_US.ISO8859-1"), "en_CR", "en_US.UTF-8"), // en_CR.UTF-8 no existe
            (None, "", "en_US.UTF-8"),
            (None, "../../tmp", "en_US.UTF-8"),
        ] {
            assert_eq!(
                pty_lang(inherited, system, dir),
                want,
                "{inherited:?} {system:?}"
            );
        }
    }

    #[test]
    fn login_shell_es_un_ejecutable_absoluto() {
        let sh = login_shell();
        assert!(usable(&sh), "{sh:?}");
        assert_eq!(passwd_shell().as_deref().map(usable), Some(true));
    }
}

//! Alias concretos de `~/.ssh/config` para importarlos (spec 7.1). Solo lectura:
//! la app nunca escribe ese archivo. Solo se miran `Host` e `Include`; lo demás
//! lo resuelve `ssh -G` cuando hace falta.

use std::fs;
use std::path::{Path, PathBuf};

/// Límite de anidamiento de `Include`, el mismo que usa OpenSSH.
const MAX_DEPTH: u32 = 16;

/// Alias de `home/.ssh/config` y sus `Include`, en orden y sin duplicados.
/// Un archivo que falta o no se puede leer se ignora, como hace `ssh`.
pub fn list(home: &Path) -> Vec<String> {
    let mut out = Vec::new();
    read(&home.join(".ssh/config"), home, 0, &mut out);
    out
}

fn read(file: &Path, home: &Path, depth: u32, out: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(file) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        // `Clave valor` o `Clave=valor`; la clave no distingue mayúsculas.
        let Some(i) = line.find(|c: char| c.is_whitespace() || c == '=') else {
            continue;
        };
        let (key, rest) = line.split_at(i);
        let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
        let args = rest.split_whitespace().map(|a| a.trim_matches('"'));
        if key.eq_ignore_ascii_case("host") {
            for a in args {
                let pattern = a.contains(['*', '?', '!']);
                if !pattern && !a.is_empty() && !out.iter().any(|x| x == a) {
                    out.push(a.to_owned());
                }
            }
        } else if key.eq_ignore_ascii_case("include") && depth < MAX_DEPTH {
            for a in args {
                for f in expand(a, home) {
                    read(&f, home, depth + 1, out);
                }
            }
        }
    }
}

/// Ruta de un `Include`: `~/` es el home y una ruta relativa cuelga de `~/.ssh`.
/// ponytail: comodines solo en el último componente (`config.d/*`), el caso
/// habitual; un glob completo pediría el crate `glob`.
fn expand(arg: &str, home: &Path) -> Vec<PathBuf> {
    let p = match arg.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if arg.starts_with('/') => PathBuf::from(arg),
        None => home.join(".ssh").join(arg),
    };
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
    let (Some(dir), Some(name)) = (p.parent(), name) else {
        return vec![];
    };
    if !name.contains(['*', '?']) {
        return vec![p];
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| wildcard(&name, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    files.sort(); // OpenSSH los lee en orden alfabético
    files
}

/// `*` y `?` como en el glob de la shell.
fn wildcard(pattern: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (pattern.chars().collect(), s.chars().collect());
    // Programación dinámica: m[j] = el prefijo del patrón casa con s[..j].
    let mut m = vec![false; s.len() + 1];
    m[0] = true;
    for &pc in &p {
        let mut next = vec![false; s.len() + 1];
        next[0] = m[0] && pc == '*';
        for j in 1..=s.len() {
            next[j] = match pc {
                '*' => next[j - 1] || m[j],
                '?' => m[j - 1],
                c => m[j - 1] && c == s[j - 1],
            };
        }
        m = next;
    }
    m[s.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempHome(PathBuf);
    impl TempHome {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("hangar-alias-{tag}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(p.join(".ssh/config.d")).unwrap();
            Self(p)
        }
        fn write(&self, rel: &str, body: &str) {
            fs::write(self.0.join(rel), body).unwrap();
        }
    }
    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn alias_con_includes() {
        let h = TempHome::new("inc");
        let abs = h.0.join("otro.conf");
        h.write(
            ".ssh/config",
            &format!(
                "# Host comentado\n\
                 Include config.d/*.conf\n\
                 Host web web-2 *.corp !bad\n  HostName 10.0.0.5\n\
                 host=db\n\
                 Host \"api\"\n\
                 Match host x\n\
                 Include ~/otro.conf {}\n\
                 Include no-existe\n\
                 Host *\n  ServerAliveInterval 15\n\
                 Host web\n",
                abs.display()
            ),
        );
        h.write(".ssh/config.d/b.conf", "Host b1\n");
        h.write(".ssh/config.d/a.conf", "HOST a1 a?\n");
        h.write(".ssh/config.d/a.txt", "Host ignorado\n");
        h.write("otro.conf", "Host bastion\n");
        assert_eq!(
            list(&h.0),
            ["a1", "b1", "web", "web-2", "db", "api", "bastion"]
        );
    }

    #[test]
    fn include_recursivo_no_cuelga() {
        let h = TempHome::new("loop");
        h.write(".ssh/config", "Host x\nInclude config\n");
        assert_eq!(list(&h.0), ["x"]);
    }

    #[test]
    fn sin_config() {
        let h = TempHome::new("vacio");
        assert!(list(&h.0).is_empty());
    }

    #[test]
    fn comodines() {
        assert!(wildcard("*.conf", "a.conf"));
        assert!(wildcard("*", ""));
        assert!(wildcard("a?c*", "abcde"));
        assert!(!wildcard("*.conf", "a.txt"));
        assert!(!wildcard("a?", "a"));
        assert!(wildcard("*a*b", "xxaxxb"));
    }
}

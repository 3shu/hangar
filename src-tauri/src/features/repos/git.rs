//! Git del sistema sin interacción (ADR-011): estado, fetch/pull/push y escaneo.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::core::binaries;
use crate::core::process::run_limited;

/// Operaciones de red: un fetch grande por una VPN lenta tarda.
pub const NET_LIMIT: Duration = Duration::from_secs(120);
const LOCAL_LIMIT: Duration = Duration::from_secs(10);
/// Tope de salida leída; `status` de un repo enorme se trunca (los contadores quedan bajos).
const KEEP: u64 = 1 << 20;
const SCAN_DEPTH: usize = 4;
const SCAN_MAX: usize = 500;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git no está instalado")]
    NoBinary,
    #[error("no es un repositorio git")]
    NotARepo,
    #[error("git no respondió a tiempo")]
    Timeout,
    #[error("{0}")]
    Failed(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    /// `None` con HEAD separado.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Entradas modificadas, en el índice o renombradas.
    pub changed: u32,
    pub untracked: u32,
    pub conflicts: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum SyncOp {
    Fetch,
    /// Solo avance rápido: nunca crea merges ni abre un editor.
    Pull,
    /// Sin `--force`.
    Push,
}

impl SyncOp {
    fn args(self) -> &'static [&'static str] {
        match self {
            Self::Fetch => &["fetch"],
            Self::Pull => &["pull", "--ff-only"],
            Self::Push => &["push"],
        }
    }
}

/// `git --no-optional-locks status --porcelain=v2 --branch`.
pub fn parse_status(out: &str) -> RepoStatus {
    let mut s = RepoStatus::default();
    for line in out.lines() {
        if let Some(h) = line.strip_prefix("# branch.head ") {
            s.branch = (h != "(detached)").then(|| h.to_owned());
        } else if let Some(u) = line.strip_prefix("# branch.upstream ") {
            s.upstream = Some(u.to_owned());
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            let mut it = ab.split(' ').map(|n| n.trim_start_matches(['+', '-']));
            s.ahead = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            s.behind = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        } else if line.starts_with("1 ") || line.starts_with("2 ") {
            s.changed += 1;
        } else if line.starts_with("u ") {
            s.conflicts += 1;
        } else if line.starts_with("? ") {
            s.untracked += 1;
        }
    }
    s
}

/// Quita las credenciales de las URLs (`https://user:token@host` → `https://***@host`).
pub fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace())
            .unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str("***");
                &tail[at..]
            }
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

/// Mensaje para la interfaz: las líneas útiles de stderr, sin `hint:`, redactadas.
fn failure(stderr: &[u8]) -> String {
    let err = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = err
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("hint:"))
        .take(3)
        .collect();
    match lines.is_empty() {
        true => "git falló sin mensaje".into(),
        false => redact(&lines.join(" ")),
    }
}

pub struct Git(PathBuf);

impl Git {
    pub fn find() -> Result<Self, GitError> {
        binaries::resolve("git", &[])
            .map(Self)
            .ok_or(GitError::NoBinary)
    }

    fn run(&self, dir: &Path, args: &[&str], limit: Duration) -> Result<String, GitError> {
        let mut c = Command::new(&self.0);
        c.arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never");
        let out = run_limited(&mut c, limit, KEEP)?;
        match out.status {
            None => Err(GitError::Timeout),
            Some(s) if s.success() => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
            Some(_) => Err(GitError::Failed(failure(&out.stderr))),
        }
    }

    /// Raíz del árbol de trabajo que contiene `dir`. Un repo bare no tiene.
    pub fn toplevel(&self, dir: &Path) -> Result<PathBuf, GitError> {
        let out = self
            .run(dir, &["rev-parse", "--show-toplevel"], LOCAL_LIMIT)
            .map_err(|e| match e {
                GitError::Failed(_) => GitError::NotARepo,
                e => e,
            })?;
        match out.trim_end_matches('\n') {
            "" => Err(GitError::NotARepo),
            p => Ok(PathBuf::from(p)),
        }
    }

    pub fn status(&self, dir: &Path) -> Result<RepoStatus, GitError> {
        let args = [
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
        ];
        Ok(parse_status(&self.run(dir, &args, LOCAL_LIMIT)?))
    }

    pub fn sync(&self, dir: &Path, op: SyncOp) -> Result<(), GitError> {
        self.run(dir, op.args(), NET_LIMIT).map(drop)
    }
}

/// Carpetas con `.git` bajo `root`, hasta `SCAN_DEPTH` niveles. No entra en un repo
/// encontrado, en carpetas ocultas, en `node_modules` ni sigue enlaces simbólicos.
pub fn scan(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if found.len() >= SCAN_MAX {
            break;
        }
        if fs::symlink_metadata(dir.join(".git")).is_ok() {
            found.push(dir);
            continue;
        }
        if depth == SCAN_DEPTH {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let skip = name.to_string_lossy().starts_with('.') || name == "node_modules";
            if !skip && e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((e.path(), depth + 1));
            }
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_porcelain_v2() {
        let out = "\
# branch.oid 1234567890abcdef
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -3
1 .M N... 100644 100644 100644 aaa bbb src/a.rs
2 R. N... 100644 100644 100644 aaa bbb R100 nuevo.rs\tviejo.rs
u UU N... 100644 100644 100644 100644 aaa bbb ccc conflicto.rs
? nuevo.txt
? otro.txt
";
        assert_eq!(
            parse_status(out),
            RepoStatus {
                branch: Some("main".into()),
                upstream: Some("origin/main".into()),
                ahead: 2,
                behind: 3,
                changed: 2,
                untracked: 2,
                conflicts: 1,
            }
        );
        let detached = parse_status("# branch.oid abc\n# branch.head (detached)\n");
        assert_eq!(detached, RepoStatus::default());
    }

    #[test]
    fn redaccion_de_credenciales() {
        assert_eq!(
            redact("fatal: unable to access 'https://user:ghp_x@github.com/o/r.git/': 403"),
            "fatal: unable to access 'https://***@github.com/o/r.git/': 403"
        );
        assert_eq!(
            redact("https://tok@h/x y ssh://git@h:22/r"),
            "https://***@h/x y ssh://***@h:22/r"
        );
        // Sin credenciales, o con `@` en la ruta: intacto.
        assert_eq!(redact("https://h/a@b"), "https://h/a@b");
        assert_eq!(redact("git@github.com:o/r.git"), "git@github.com:o/r.git");
        assert_eq!(redact("sin url"), "sin url");
    }

    #[test]
    fn mensaje_de_fallo() {
        let err = b"hint: Diverging branches\nfatal: Not possible to fast-forward, aborting.\n";
        assert_eq!(
            failure(err),
            "fatal: Not possible to fast-forward, aborting."
        );
        assert_eq!(failure(b""), "git falló sin mensaje");
    }

    #[test]
    fn escaneo() {
        let d = std::env::temp_dir().join(format!("hangar-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        for p in [
            "a/.git",
            "a/sub/.git",
            "b/c/d/.git",
            "x/1/2/3/4/.git",
            ".oculto/r/.git",
            "node_modules/m/.git",
        ] {
            fs::create_dir_all(d.join(p)).unwrap();
        }
        fs::create_dir_all(d.join("wt")).unwrap();
        fs::write(d.join("wt/.git"), b"gitdir: /otro\n").unwrap(); // worktree: .git es un archivo
        std::os::unix::fs::symlink(d.join("a"), d.join("enlace")).unwrap();

        let rel: Vec<_> = scan(&d)
            .into_iter()
            .map(|p| p.strip_prefix(&d).unwrap().to_owned())
            .collect();
        assert_eq!(rel, [PathBuf::from("a"), "b/c/d".into(), "wt".into()]);
        let _ = fs::remove_dir_all(&d);
    }

    /// git real contra un remoto `file://`: status, push, fetch, pull y errores.
    #[test]
    fn git_real() {
        let Ok(git) = Git::find() else { return };
        let d = std::env::temp_dir().join(format!("hangar-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let sh = |dir: &Path, args: &[&str]| {
            let ok = Command::new(&git.0)
                .arg("-C")
                .arg(dir)
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "init.defaultBranch=main",
                ])
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .output()
                .unwrap();
            assert!(
                ok.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&ok.stderr)
            );
        };
        let (remote, a, b) = (d.join("remote.git"), d.join("a"), d.join("b"));
        sh(&d, &["init", "--bare", "remote.git"]);
        sh(&d, &["clone", "-q", remote.to_str().unwrap(), "a"]);
        fs::write(a.join("f"), "1").unwrap();
        sh(&a, &["add", "f"]);
        sh(&a, &["commit", "-qm", "uno"]);
        fs::create_dir_all(a.join("sub")).unwrap();
        assert_eq!(
            git.toplevel(&a.join("sub"))
                .unwrap()
                .canonicalize()
                .unwrap(),
            a.canonicalize().unwrap()
        );
        assert!(matches!(git.toplevel(&remote), Err(GitError::NotARepo)));
        assert!(matches!(git.toplevel(&d), Err(GitError::NotARepo)));

        fs::write(a.join("nuevo"), "x").unwrap();
        let s = git.status(&a).unwrap();
        assert_eq!(
            (s.branch.as_deref(), s.untracked, s.upstream),
            (Some("main"), 1, Some("origin/main".into()))
        );
        sh(&a, &["push", "-q", "-u", "origin", "main"]);

        sh(&d, &["clone", "-q", remote.to_str().unwrap(), "b"]);
        fs::write(a.join("f"), "1b").unwrap();
        sh(&a, &["commit", "-qam", "dos"]);
        git.sync(&a, SyncOp::Push).unwrap();
        git.sync(&b, SyncOp::Fetch).unwrap();
        assert_eq!(git.status(&b).unwrap().behind, 1);
        git.sync(&b, SyncOp::Pull).unwrap();
        assert_eq!(fs::read_to_string(b.join("f")).unwrap(), "1b");

        // Divergencia: pull --ff-only falla con mensaje y no crea merge.
        fs::write(a.join("f"), "2").unwrap();
        sh(&a, &["commit", "-qam", "a"]);
        sh(&a, &["push", "-q"]);
        fs::write(b.join("g"), "b").unwrap();
        sh(&b, &["add", "g"]);
        sh(&b, &["commit", "-qm", "b"]);
        let e = git.sync(&b, SyncOp::Pull).unwrap_err();
        assert!(
            matches!(&e, GitError::Failed(m) if m.contains("fast-forward")),
            "{e:?}"
        );
        let s = git.status(&b).unwrap();
        assert_eq!((s.ahead, s.behind), (1, 1));
        assert!(matches!(
            git.sync(&b, SyncOp::Push),
            Err(GitError::Failed(_))
        ));
        let _ = fs::remove_dir_all(&d);
    }
}

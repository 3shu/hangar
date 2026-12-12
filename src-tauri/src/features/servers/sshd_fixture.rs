//! `sshd` real en Docker para las pruebas `#[ignore]` (imagen de `tests-fixtures/sshd`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub fn docker(args: &[&str]) -> Option<String> {
    let o = Command::new("docker").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

pub fn keygen(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    let ok = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&p)
        .status()
        .unwrap()
        .success();
    assert!(ok);
    p
}

/// Contenedor en marcha; se borra al soltarlo.
pub struct Sshd {
    id: String,
    pub port: u16,
    /// Salida de `ssh-keyscan`, lista para un `known_hosts`.
    pub scanned: String,
}

impl Sshd {
    /// Arranca el contenedor autorizando `pubkey` y espera a que `sshd` responda.
    pub fn start(pubkey: &Path) -> Self {
        let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests-fixtures/sshd");
        docker(&["build", "-q", "-t", "hangar-sshd-test", fixture]).expect("docker build");
        let key = fs::read_to_string(pubkey).unwrap();
        let id = docker(&[
            "run",
            "-d",
            "--rm",
            "-p",
            "127.0.0.1::22",
            "-e",
            &format!("PUBKEY={}", key.trim()),
            "hangar-sshd-test",
        ])
        .expect("docker run");
        let mut s = Sshd {
            port: 0,
            scanned: String::new(),
            id,
        };
        s.port = docker(&["port", &s.id, "22"])
            .unwrap()
            .rsplit(':')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        for _ in 0..50 {
            let o = Command::new("ssh-keyscan")
                .args(["-p", &s.port.to_string(), "127.0.0.1"])
                .output()
                .unwrap();
            s.scanned = String::from_utf8_lossy(&o.stdout).into_owned();
            if !s.scanned.is_empty() {
                return s;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        panic!("sshd no respondió");
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        let _ = Command::new("docker").args(["rm", "-f", &self.id]).output();
    }
}

//! Ejecutor de transferencias: un hilo por rsync que lee el progreso, detecta el
//! final y cancela terminando el grupo completo (rsync + ssh).

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use super::rsync::{Progress, parse_progress};
use crate::core::process::{ProcessError, ProcessManager};
use crate::features::servers::reach::{Reach, classify};
use crate::features::tunnels::ssh::detail;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed(String),
    Canceled,
}

struct Run {
    cut: Sender<()>,
    thread: JoinHandle<()>,
}

type Runs = Arc<Mutex<HashMap<u32, Run>>>;

#[derive(Default)]
pub struct Transfers {
    pm: ProcessManager,
    runs: Runs,
}

/// Latencia máxima de la cancelación y de detectar el final.
const TICK: Duration = Duration::from_millis(200);
const KEEP_LINES: usize = 20;
/// Espera a que los lectores vacíen lo pendiente tras terminar el grupo.
const READER_GRACE: Duration = Duration::from_millis(200);

impl Transfers {
    pub fn new(pm: ProcessManager) -> Self {
        Self {
            pm,
            runs: Runs::default(),
        }
    }

    /// Lanza `cmd` (rsync). `on_done` recibe el resultado y los últimos bytes vistos.
    pub fn start(
        &self,
        id: u32,
        mut cmd: Command,
        on_progress: impl Fn(Progress) + Send + 'static,
        on_done: impl FnOnce(Outcome, u64) + Send + 'static,
    ) -> Result<(), ProcessError> {
        let (out, out_w) = std::io::pipe()?;
        cmd.stdin(Stdio::null())
            .stdout(out_w)
            .stderr(Stdio::piped());
        // `cmd` se suelta dentro de spawn: el extremo de escritura queda solo en rsync.
        let (pid, _, err) = self.pm.spawn("rsync", cmd)?;
        let bytes = Arc::new(AtomicU64::new(0));
        let lines = Arc::new(Mutex::new(VecDeque::new()));
        let (done, readers_done) = mpsc::channel::<()>();
        {
            let (bytes, done) = (bytes.clone(), done.clone());
            std::thread::spawn(move || {
                let _done = done;
                read_progress(out, |p| {
                    bytes.store(p.bytes, Ordering::Relaxed);
                    on_progress(p);
                });
            });
        }
        if let Some(err) = err {
            let lines = lines.clone();
            std::thread::spawn(move || {
                let _done = done;
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let mut l = lock(&lines);
                    if l.len() == KEEP_LINES {
                        l.pop_front();
                    }
                    l.push_back(line);
                }
            });
        }
        let (cut, rx) = mpsc::channel();
        let pm = self.pm.clone();
        let runs = self.runs.clone();
        let mut runs_now = lock(&self.runs);
        let thread = std::thread::spawn(move || {
            let outcome = watch(id, pid, &pm, &rx, &readers_done, &lines);
            on_done(outcome, bytes.load(Ordering::Relaxed));
            lock(&runs).remove(&id);
        });
        runs_now.insert(id, Run { cut, thread });
        Ok(())
    }

    /// Termina el rsync y espera a `on_done`. `false` si ya no corría.
    pub fn cancel(&self, id: u32) -> bool {
        let Some(run) = lock(&self.runs).remove(&id) else {
            return false;
        };
        finish(run);
        true
    }

    /// Al salir de la app, antes de `shutdown_all`: cancela todas a la vez.
    pub fn cancel_all(&self) {
        let runs: Vec<_> = lock(&self.runs).drain().map(|(_, r)| r).collect();
        for r in &runs {
            let _ = r.cut.send(());
        }
        runs.into_iter().for_each(finish);
    }

    #[cfg(test)]
    fn is_running(&self, id: u32) -> bool {
        lock(&self.runs).contains_key(&id)
    }
}

fn finish(run: Run) {
    let _ = run.cut.send(());
    if run.thread.join().is_err() {
        tracing::error!("el hilo de la transferencia terminó con pánico");
    }
}

fn watch(
    id: u32,
    pid: u64,
    pm: &ProcessManager,
    rx: &mpsc::Receiver<()>,
    readers_done: &mpsc::Receiver<()>,
    lines: &Mutex<VecDeque<String>>,
) -> Outcome {
    let (cut, ok) = loop {
        if !matches!(rx.recv_timeout(TICK), Err(RecvTimeoutError::Timeout)) {
            break (true, false);
        }
        match pm.try_wait(pid) {
            Ok(None) => {}
            Ok(Some(ok)) => break (false, ok),
            Err(e) => {
                tracing::warn!(id, error = %e, "no se pudo consultar rsync");
                break (false, false);
            }
        }
    };
    if let Err(e) = pm.terminate(pid) {
        tracing::warn!(id, error = %e, "no se pudo terminar rsync");
    }
    // Los dos lectores sueltan su emisor al cerrar; un nieto fuera del grupo
    // (ProxyCommand con setsid) podría retenerlos: no se le espera más.
    for _ in 0..2 {
        if readers_done.recv_timeout(READER_GRACE).is_err() {
            break;
        }
    }
    let outcome = if cut {
        Outcome::Canceled
    } else if ok {
        Outcome::Completed
    } else {
        Outcome::Failed(message(
            &Vec::from(std::mem::take(&mut *lock(lines))).join("\n"),
        ))
    };
    tracing::info!(id, ?outcome, "transferencia terminada");
    outcome
}

/// Mensaje para el usuario: los fallos de SSH conocidos, explicados; si no, la
/// primera línea `rsync: ` (la causa; las siguientes son consecuencias, como
/// `code 23` o `Broken pipe`) y, sin ninguna, la última de stderr (ssh).
pub fn message(stderr: &str) -> String {
    match classify(false, stderr) {
        Reach::HostKeyUnknown => {
            "host desconocido: conéctate una vez desde una terminal para aceptar su huella".into()
        }
        Reach::HostKeyChanged => {
            "la huella del servidor cambió: posible suplantación, revisa known_hosts".into()
        }
        Reach::AuthFailed => "autenticación fallida: revisa la llave o el agente SSH".into(),
        _ if stderr.trim().is_empty() => "rsync terminó con error".into(),
        _ => stderr
            .lines()
            .find(|l| l.starts_with("rsync: "))
            .map_or_else(|| detail(stderr), detail),
    }
}

/// Parte por `\r` y `\n` (progress2 reescribe la línea con `\r`).
fn read_progress(mut r: impl Read, mut f: impl FnMut(Progress)) {
    let mut buf = [0u8; 4096];
    let mut line = Vec::new();
    while let Ok(n) = r.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\r' || b == b'\n' {
                if let Some(p) = parse_progress(&String::from_utf8_lossy(&line)) {
                    f(p);
                }
                line.clear();
            } else if line.len() < 1024 {
                line.push(b);
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn sh(script: &str) -> Command {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(script);
        c
    }

    /// Lanza y espera `on_done`; devuelve (resultado, bytes, progresos vistos).
    fn run(
        t: &Transfers,
        id: u32,
        script: &str,
        cancel_after: Option<Duration>,
    ) -> (Outcome, u64, usize) {
        let seen = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let s = seen.clone();
        t.start(
            id,
            sh(script),
            move |_| {
                s.fetch_add(1, Ordering::Relaxed);
            },
            move |o, b| tx.send((o, b)).unwrap(),
        )
        .unwrap();
        if let Some(d) = cancel_after {
            std::thread::sleep(d);
            assert!(t.cancel(id));
        }
        let (o, b) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        (o, b, seen.load(Ordering::Relaxed) as usize)
    }

    const PROGRESS: &str =
        "printf '      1,000B  10%%  1.00MB/s  0:00:09\\r      5,000B  50%%  1.00MB/s  0:00:05\\r'";

    #[test]
    fn completa_con_progreso() {
        let t = Transfers::default();
        let (o, b, n) = run(&t, 1, &format!("{PROGRESS}; echo 'sending x' "), None);
        assert_eq!((o, b, n), (Outcome::Completed, 5000, 2));
        let deadline = Instant::now() + Duration::from_secs(1);
        while t.is_running(1) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(t.pm.len(), 0);
    }

    #[test]
    fn falla_con_mensaje() {
        let t = Transfers::default();
        let (o, ..) = run(
            &t,
            1,
            "echo 'Host key verification failed.' >&2; exit 255",
            None,
        );
        assert!(matches!(o, Outcome::Failed(m) if m.starts_with("host desconocido")));
        let (o, ..) = run(
            &t,
            2,
            "echo 'rsync: change_dir \"/nope\" failed' >&2; exit 23",
            None,
        );
        assert_eq!(
            o,
            Outcome::Failed("rsync: change_dir \"/nope\" failed".into())
        );
        // stderr real (rsync 3.5.2) con un origen remoto inexistente.
        let real = "rsync: [sender] link_stat \"/home/h/x\" failed: No such file or directory (2)\n\
                    rsync error: some files/attrs were not transferred (code 23)\n\
                    rsync: [Receiver] write error: Broken pipe (32)";
        assert!(message(real).starts_with("rsync: [sender] link_stat"));
        let ssh = "ssh: connect to host x port 22: Connection refused";
        assert_eq!(message(ssh), ssh);
    }

    #[test]
    fn cancela_sin_dejar_procesos() {
        let t = Transfers::default();
        // Centinela propio: las pruebas de túneles usan 3601-3603 en paralelo.
        let script = format!("{PROGRESS}; sleep 3612 & sleep 3612");
        let (o, b, _) = run(&t, 1, &script, Some(Duration::from_millis(300)));
        assert_eq!((o, b), (Outcome::Canceled, 5000));
        assert!(!t.is_running(1));
        assert_eq!(t.pm.len(), 0);
        let alive = Command::new("pgrep")
            .args(["-f", "sleep 3612"])
            .status()
            .is_ok_and(|s| s.success());
        assert!(!alive, "quedó un proceso del grupo");
        assert!(!t.cancel(1));
    }

    #[test]
    fn cancel_all_espera_a_todas() {
        let t = Transfers::default();
        let (tx, rx) = mpsc::channel();
        for id in [1, 2] {
            let tx = tx.clone();
            t.start(
                id,
                sh("exec sleep 3613"),
                |_| {},
                move |o, _| tx.send(o).unwrap(),
            )
            .unwrap();
        }
        t.cancel_all();
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            [Outcome::Canceled, Outcome::Canceled]
        );
        assert_eq!(t.pm.len(), 0);
    }
}

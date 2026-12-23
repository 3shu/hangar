//! Supervisor de túneles: un hilo por túnel activo que lanza el `ssh -N`, detecta
//! cuándo queda activo, reintenta con espera creciente y para limpio.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::ssh::{backoff, detail, fatal, port_free};
use crate::core::error::Msg;
use crate::core::process::ProcessManager;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TunnelState {
    Stopped,
    Starting,
    Active,
    Retrying { attempt: u32, error: Msg },
    Failed { error: Msg },
}

impl TunnelState {
    fn name(&self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Active => "active",
            Self::Retrying { .. } => "retrying",
            Self::Failed { .. } => "failed",
        }
    }
}

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    pub id: u32,
    pub state: TunnelState,
}

type Emit = dyn Fn(TunnelStatus) + Send + Sync;

/// Estado compartido con los hilos: cada cambio se guarda, se registra y se emite.
#[derive(Clone)]
struct States {
    map: Arc<Mutex<HashMap<u32, TunnelState>>>,
    emit: Arc<Emit>,
}

impl States {
    fn get(&self, id: u32) -> TunnelState {
        lock(&self.map)
            .get(&id)
            .cloned()
            .unwrap_or(TunnelState::Stopped)
    }

    fn set(&self, id: u32, state: TunnelState) {
        if lock(&self.map).insert(id, state.clone()).as_ref() == Some(&state) {
            return;
        }
        tracing::info!(id, state = state.name(), "túnel");
        (self.emit)(TunnelStatus { id, state });
    }
}

struct Run {
    cut: Sender<()>,
    thread: JoinHandle<()>,
}

pub struct Tunnels {
    pm: ProcessManager,
    states: States,
    // ponytail: un solo lock para start/stop de todos los túneles, tomado mientras se
    // espera al hilo (≤ plazos de terminación). Lock por túnel si llega a notarse.
    runs: Mutex<HashMap<u32, Run>>,
}

/// Cada cuánto el hilo mira el proceso; también la latencia máxima de `stop`.
const TICK: Duration = Duration::from_millis(200);
/// Tiempo vivo tras `Authenticated to` para dar por bueno el reenvío.
const SETTLE: Duration = Duration::from_secs(1);
const KEEP_LINES: usize = 50;
/// Espera máxima a que el lector de stderr vacíe lo pendiente tras terminar.
const READER_GRACE: Duration = Duration::from_millis(100);

impl Tunnels {
    pub fn new(pm: ProcessManager, emit: impl Fn(TunnelStatus) + Send + Sync + 'static) -> Self {
        Self {
            pm,
            states: States {
                map: Arc::default(),
                emit: Arc::new(emit),
            },
            runs: Mutex::default(),
        }
    }

    /// Lanza el túnel; si ya corría, lo detiene antes. `local_port` (en `-L`/`-D`)
    /// se comprueba libre antes de cada intento.
    pub fn start(
        &self,
        id: u32,
        local_port: Option<u16>,
        make: impl Fn() -> Command + Send + 'static,
    ) {
        let mut runs = lock(&self.runs);
        if let Some(old) = runs.remove(&id) {
            finish(old);
        }
        let (cut, rx) = mpsc::channel();
        let pm = self.pm.clone();
        let states = self.states.clone();
        let thread = std::thread::spawn(move || supervise(id, local_port, make, &pm, &states, &rx));
        runs.insert(id, Run { cut, thread });
    }

    /// Termina el proceso y deja `Stopped`. Bloqueante.
    pub fn stop(&self, id: u32) {
        if let Some(run) = lock(&self.runs).remove(&id) {
            finish(run);
        }
        // También limpia un `Failed`: el hilo ya había terminado.
        self.states.set(id, TunnelState::Stopped);
    }

    /// Al salir de la app: corta todos a la vez sin tocar `enabled`. Debe ir antes
    /// de `shutdown_all`; si no, un hilo vería morir su `ssh` y lo relanzaría.
    pub fn stop_all(&self) {
        let runs: Vec<_> = lock(&self.runs).drain().map(|(_, r)| r).collect();
        for r in &runs {
            let _ = r.cut.send(());
        }
        runs.into_iter().for_each(finish);
    }

    pub fn state(&self, id: u32) -> TunnelState {
        self.states.get(id)
    }

    pub fn is_running(&self, id: u32) -> bool {
        matches!(
            self.state(id),
            TunnelState::Starting | TunnelState::Active | TunnelState::Retrying { .. }
        )
    }
}

fn finish(run: Run) {
    let _ = run.cut.send(()); // el hilo puede haber terminado ya
    if run.thread.join().is_err() {
        tracing::error!("el hilo del túnel terminó con pánico");
    }
}

/// Lo que el lector de stderr deja para el supervisor.
#[derive(Default)]
struct Log {
    lines: VecDeque<String>,
    authenticated: Option<Instant>,
}

/// `true` si llegó el corte (o se soltó el emisor) durante la espera.
fn cut_within(rx: &mpsc::Receiver<()>, wait: Duration) -> bool {
    !matches!(rx.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
}

fn supervise(
    id: u32,
    local_port: Option<u16>,
    make: impl Fn() -> Command,
    pm: &ProcessManager,
    states: &States,
    rx: &mpsc::Receiver<()>,
) {
    let mut attempt = 0u32;
    loop {
        if local_port.is_some_and(|p| !port_free(p)) {
            return states.set(id, failed(Msg::PortInUse));
        }
        if attempt == 0 {
            states.set(id, TunnelState::Starting);
        }
        let mut cmd = make();
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let (pid, _, stderr) = match pm.spawn("tunnel", cmd) {
            Ok(r) => r,
            Err(e) => {
                let text = e.to_string();
                return states.set(id, failed(Msg::Internal { text }));
            }
        };
        let log = Arc::new(Mutex::new(Log::default()));
        // El lector avisa al terminar soltando `done`; no se le hace join.
        let (done, reader_done) = mpsc::channel::<()>();
        if let Some(err) = stderr {
            let log = log.clone();
            std::thread::spawn(move || {
                let _done = done;
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    let mut l = lock(&log);
                    if l.authenticated.is_none() && line.contains("Authenticated to") {
                        l.authenticated = Some(Instant::now());
                    }
                    if l.lines.len() == KEEP_LINES {
                        l.lines.pop_front();
                    }
                    l.lines.push_back(line);
                }
            });
        }

        let mut cut = false;
        loop {
            if cut_within(rx, TICK) {
                cut = true;
                break;
            }
            match pm.try_wait(pid) {
                Ok(None) => {}
                Ok(Some(_)) => break,
                Err(e) => {
                    tracing::warn!(id, error = %e, "no se pudo consultar el túnel");
                    break;
                }
            }
            let settled = lock(&log)
                .authenticated
                .is_some_and(|t| t.elapsed() >= SETTLE);
            if settled && states.get(id) != TunnelState::Active {
                states.set(id, TunnelState::Active);
                attempt = 0;
            }
        }
        // Recoge el grupo; con el líder ya muerto vuelve enseguida.
        if let Err(e) = pm.terminate(pid) {
            tracing::warn!(id, error = %e, "no se pudo terminar el túnel");
        }
        // Normalmente stderr ya se cerró con el grupo. Un nieto fuera del grupo
        // (ProxyCommand con setsid) puede tenerlo abierto: no se le espera más.
        let _ = reader_done.recv_timeout(READER_GRACE);
        if cut {
            return states.set(id, TunnelState::Stopped);
        }
        let err = Vec::from(std::mem::take(&mut lock(&log).lines)).join("\n");
        if fatal(&err) {
            return states.set(id, failed(Msg::raw(detail(&err))));
        }
        attempt += 1;
        states.set(
            id,
            TunnelState::Retrying {
                attempt,
                error: Msg::raw(detail(&err)),
            },
        );
        if cut_within(rx, backoff(attempt)) {
            return states.set(id, TunnelState::Stopped);
        }
    }
}

fn failed(error: Msg) -> TunnelState {
    TunnelState::Failed { error }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn sh(script: &'static str) -> impl Fn() -> Command + Send + 'static {
        move || {
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(script);
            c
        }
    }

    fn new() -> (Tunnels, ProcessManager, Arc<Mutex<Vec<TunnelStatus>>>) {
        let pm = ProcessManager::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = seen.clone();
        let t = Tunnels::new(pm.clone(), move |st| lock(&s).push(st));
        (t, pm, seen)
    }

    fn wait_state(t: &Tunnels, id: u32, pred: impl Fn(&TunnelState) -> bool) -> TunnelState {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let s = t.state(id);
            if pred(&s) {
                return s;
            }
            assert!(Instant::now() < deadline, "estado final: {s:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn running(pattern: &str) -> bool {
        Command::new("pgrep")
            .args(["-f", pattern])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    const ACTIVE: &str = "echo 'Authenticated to x' >&2; exec sleep 3601";

    #[test]
    fn llega_a_activo_y_para_limpio() {
        let (t, pm, seen) = new();
        t.start(1, None, sh(ACTIVE));
        wait_state(&t, 1, |s| *s == TunnelState::Active);
        assert!(running("sleep 3601"));
        t.stop(1);
        assert_eq!(t.state(1), TunnelState::Stopped);
        assert!(!running("sleep 3601"));
        assert_eq!(pm.len(), 0);
        let kinds: Vec<_> = lock(&seen).iter().map(|s| s.state.name()).collect();
        assert_eq!(kinds, ["starting", "active", "stopped"]);
    }

    #[test]
    fn fallo_fatal_no_reintenta() {
        let (t, _, _) = new();
        t.start(
            1,
            None,
            sh("echo 'Permission denied (publickey).' >&2; exit 255"),
        );
        let failed = TunnelState::Failed {
            error: Msg::raw("Permission denied (publickey)."),
        };
        wait_state(&t, 1, |s| *s == failed);
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(t.state(1), failed);
    }

    #[test]
    fn fallo_transitorio_reintenta() {
        let (t, _, _) = new();
        t.start(1, None, sh("echo 'Connection refused' >&2; exit 255"));
        let s = wait_state(&t, 1, |s| matches!(s, TunnelState::Retrying { .. }));
        assert_eq!(
            s,
            TunnelState::Retrying {
                attempt: 1,
                error: Msg::raw("Connection refused")
            }
        );
        wait_state(&t, 1, |s| {
            matches!(s, TunnelState::Retrying { attempt: 2, .. })
        });
        t.stop(1);
    }

    #[test]
    fn stop_durante_espera() {
        let (t, _, _) = new();
        t.start(1, None, sh("echo 'Connection refused' >&2; exit 255"));
        wait_state(&t, 1, |s| {
            matches!(s, TunnelState::Retrying { attempt: 2, .. })
        });
        let started = Instant::now();
        t.stop(1);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(t.state(1), TunnelState::Stopped);
    }

    #[test]
    fn muere_sin_stderr_reintenta() {
        let (t, _, _) = new();
        t.start(1, None, sh("exit 1"));
        let s = wait_state(&t, 1, |s| matches!(s, TunnelState::Retrying { .. }));
        assert_eq!(
            s,
            TunnelState::Retrying {
                attempt: 1,
                error: Msg::raw("")
            }
        );
        t.stop(1);
    }

    #[test]
    fn puerto_ocupado_falla() {
        let (t, _, _) = new();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let called = Arc::new(AtomicBool::new(false));
        let c = called.clone();
        t.start(1, Some(port), move || {
            c.store(true, Ordering::SeqCst);
            Command::new("/usr/bin/true")
        });
        let failed = TunnelState::Failed {
            error: Msg::PortInUse,
        };
        wait_state(&t, 1, |s| *s == failed);
        assert!(!called.load(Ordering::SeqCst));
    }

    /// Un nieto fuera del grupo (ProxyCommand que hace setsid) hereda stderr: el
    /// supervisor no debe quedarse esperando a que lo cierre.
    #[test]
    fn nieto_con_stderr_no_bloquea() {
        let (t, _, _) = new();
        t.start(
            1,
            None,
            sh("perl -MPOSIX -e 'POSIX::setsid(); sleep 3603' & echo 'Connection refused' >&2; exit 255"),
        );
        wait_state(&t, 1, |s| matches!(s, TunnelState::Retrying { .. }));
        let started = Instant::now();
        t.stop(1);
        let took = started.elapsed();
        let _ = Command::new("pkill").args(["-f", "sleep 3603"]).status();
        // Margen para un CI cargado: si esperase al nieto serían 3603 s.
        assert!(took < Duration::from_secs(5), "{took:?}");
    }

    #[test]
    fn stop_all_para_todos_en_paralelo() {
        let (t, pm, _) = new();
        let stubborn = "trap '' HUP; echo 'Authenticated to x' >&2; while :; do sleep 0.05; done";
        t.start(1, None, sh(stubborn));
        t.start(2, None, sh(stubborn));
        wait_state(&t, 1, |s| *s == TunnelState::Active);
        wait_state(&t, 2, |s| *s == TunnelState::Active);
        let started = Instant::now();
        t.stop_all();
        // En serie serían 2 × 2 s de gracia de SIGHUP.
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(pm.len(), 0);
    }

    #[test]
    fn start_dos_veces_un_proceso() {
        let (t, pm, _) = new();
        let script = "echo 'Authenticated to x' >&2; exec sleep 3602";
        t.start(1, None, sh(script));
        wait_state(&t, 1, |s| *s == TunnelState::Active);
        t.start(1, None, sh(script));
        // El segundo arranque pasa por Stopped/Starting antes de volver a Active.
        wait_state(&t, 1, |s| *s != TunnelState::Active);
        wait_state(&t, 1, |s| *s == TunnelState::Active);
        assert_eq!(pm.len(), 1);
        t.stop(1);
        assert!(!running("sleep 3602"));
    }
}

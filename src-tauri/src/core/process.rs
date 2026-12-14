//! ProcessManager: procesos administrados por Hangar, cada uno en su propio
//! grupo, con terminación ordenada del grupo completo (SIGHUP → SIGTERM → SIGKILL).

use std::collections::HashMap;
use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::process::{ChildStderr, Command, ExitStatus, Stdio};
use std::sync::mpsc;

use portable_pty::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error("proceso {0} no registrado")]
    NotFound(u64),
    #[error("no se pudo iniciar el proceso: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("el grupo {0} sigue vivo tras SIGKILL")]
    Survived(i32),
}

/// Plazos de cada fase de la terminación.
#[derive(Debug, Clone, Copy)]
pub struct Grace {
    pub hup: Duration,
    pub term: Duration,
    pub kill: Duration,
}

impl Default for Grace {
    fn default() -> Self {
        Self {
            hup: Duration::from_secs(2),
            term: Duration::from_secs(3),
            kill: Duration::from_secs(1),
        }
    }
}

type BoxedChild = Box<dyn Child + Send + Sync>;

struct Managed {
    owner: String,
    child: BoxedChild,
}

/// Clonable: los clones comparten el registro (los hilos de los túneles lo usan).
#[derive(Clone, Default)]
pub struct ProcessManager {
    grace: Grace,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    procs: Mutex<HashMap<u64, Managed>>,
    next_id: AtomicU64,
}

impl ProcessManager {
    /// Inicia `cmd` como líder de un grupo nuevo. Devuelve (id, pgid, stderr),
    /// con stderr solo si `cmd` lo pidió con `Stdio::piped()`.
    pub fn spawn(
        &self,
        owner: &str,
        mut cmd: Command,
    ) -> Result<(u64, i32, Option<ChildStderr>), ProcessError> {
        let mut child = cmd.process_group(0).spawn()?;
        let stderr = child.stderr.take();
        let (id, pgid) = self.adopt(owner, Box::new(child));
        Ok((id, pgid, stderr))
    }

    /// `Some(éxito)` si el líder ya terminó. El proceso sigue registrado: el llamador
    /// hace después `terminate(id)`, que recoge lo que quede del grupo.
    pub fn try_wait(&self, id: u64) -> Result<Option<bool>, ProcessError> {
        let mut procs = self.lock();
        let m = procs.get_mut(&id).ok_or(ProcessError::NotFound(id))?;
        Ok(m.child.try_wait()?.map(|s| s.success()))
    }

    /// Registra un hijo ya lanzado que lidera su propio grupo (p. ej. el de un PTY,
    /// que hace `setsid`). Devuelve (id, pgid).
    pub fn adopt(&self, owner: &str, child: BoxedChild) -> (u64, i32) {
        let pgid = child.process_id().map_or(0, |p| p as i32);
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        tracing::info!(id, pgid, owner, "proceso iniciado");
        self.lock().insert(
            id,
            Managed {
                owner: owner.to_owned(),
                child,
            },
        );
        (id, pgid)
    }

    pub fn terminate(&self, id: u64) -> Result<(), ProcessError> {
        let m = self.lock().remove(&id).ok_or(ProcessError::NotFound(id))?;
        stop(id, m, self.grace)
    }

    /// Termina todos los procesos en paralelo. Pensado para la salida de la app.
    pub fn shutdown_all(&self) {
        let all: Vec<_> = self.lock().drain().collect();
        let grace = self.grace;
        std::thread::scope(|s| {
            for (id, m) in all {
                s.spawn(move || {
                    if let Err(e) = stop(id, m, grace) {
                        tracing::error!(id, error = %e, "no se pudo terminar el proceso");
                    }
                });
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Managed>> {
        // un panic con el lock tomado no invalida el mapa
        self.shared.procs.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn stop(id: u64, mut m: Managed, grace: Grace) -> Result<(), ProcessError> {
    let Some(pgid) = m.child.process_id().map(|p| p as i32).filter(|&p| p > 0) else {
        return Ok(()); // ya recogido: nada que señalar (killpg(0) mataría nuestro grupo)
    };
    let phases = [
        (libc::SIGHUP, grace.hup),
        (libc::SIGTERM, grace.term),
        (libc::SIGKILL, grace.kill),
    ];
    for (sig, wait) in phases {
        // SAFETY: killpg no toca memoria; un grupo ya inexistente solo da ESRCH.
        unsafe { libc::killpg(pgid, sig) };
        if wait_group_gone(pgid, &mut m.child, wait) {
            tracing::info!(id, pgid, owner = %m.owner, sig, "proceso terminado");
            return Ok(());
        }
    }
    Err(ProcessError::Survived(pgid))
}

// ponytail: sondeo cada 10 ms; el pgid podría reutilizarse tras morir el grupo,
// improbable dentro de los plazos de terminación. kqueue/EVFILT_PROC si molesta.
fn wait_group_gone(pgid: i32, child: &mut BoxedChild, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        // Recoger al líder: un zombie sigue contando como miembro del grupo.
        let _ = child.try_wait();
        // SAFETY: señal 0 solo comprueba existencia.
        let gone = unsafe { libc::killpg(pgid, 0) } != 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
        if gone {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Salida de [`run_limited`]. `status` es `None` si venció el plazo.
pub struct Limited {
    pub status: Option<ExitStatus>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Ejecuta un comando corto en una sesión propia (`setsid`: sin terminal de control,
/// así que ssh o git no pueden preguntar nada). Al terminar, o al vencer `limit`, se
/// mata el grupo entero (ssh, su `ProxyCommand`, los helpers de git). stdout y
/// stderr se leen en hilos con tope `keep` y el resto se descarta, para que ni una
/// salida enorme ni un hijo rezagado con el pipe abierto alarguen la espera.
// ponytail: fuera del ProcessManager; dura como mucho `limit`. Un helper que haga
// su propio `setsid` escapa del grupo; registrarlo si llega a pasar.
pub fn run_limited(cmd: &mut Command, limit: Duration, keep: u64) -> io::Result<Limited> {
    let start = Instant::now();
    // SAFETY: setsid es async-signal-safe y no toca memoria del padre.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pgid = child.id() as i32;
    let drain = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = mpsc::channel();
        if let Some(mut r) = r {
            std::thread::spawn(move || {
                let mut kept = Vec::new();
                let _ = (&mut r).take(keep).read_to_end(&mut kept);
                let _ = io::copy(&mut r, &mut io::sink());
                let _ = tx.send(kept);
            });
        }
        rx
    };
    let out = drain(child.stdout.take().map(|r| Box::new(r) as _));
    let err = drain(child.stderr.take().map(|r| Box::new(r) as _));
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if start.elapsed() >= limit {
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // SAFETY: killpg no toca memoria; pgid > 0 es la sesión que creamos. Si ya no
    // queda nadie en ella, solo devuelve ESRCH.
    unsafe { libc::killpg(pgid, libc::SIGKILL) };
    if status.is_none() {
        let _ = child.wait();
    }
    // Tras matar el grupo los pipes se cierran enseguida; el tope cubre a un hijo
    // que escapara del grupo.
    let wait = Duration::from_millis(500);
    Ok(Limited {
        status,
        stdout: out.recv_timeout(wait).unwrap_or_default(),
        stderr: err.recv_timeout(wait).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast() -> ProcessManager {
        ProcessManager {
            grace: Grace {
                hup: Duration::from_millis(300),
                term: Duration::from_millis(300),
                kill: Duration::from_millis(500),
            },
            ..Default::default()
        }
    }

    fn sh(script: &str) -> Command {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(script);
        c
    }

    fn group_alive(pgid: i32) -> bool {
        // SAFETY: señal 0 solo comprueba existencia.
        unsafe { libc::killpg(pgid, 0) == 0 }
    }

    #[test]
    fn hup_basta_para_un_proceso_normal() {
        let pm = fast();
        let (id, pgid, _) = pm.spawn("test", sh("sleep 60")).unwrap();
        let t = Instant::now();
        pm.terminate(id).unwrap();
        assert!(
            t.elapsed() < Duration::from_millis(300),
            "no debió esperar a SIGTERM"
        );
        assert!(!group_alive(pgid));
        assert_eq!(pm.len(), 0);
    }

    #[test]
    fn sigkill_si_ignora_hup_y_term() {
        let pm = fast();
        let (id, pgid, _) = pm
            .spawn("test", sh("trap '' HUP TERM; while :; do sleep 0.05; done"))
            .unwrap();
        std::thread::sleep(Duration::from_millis(100)); // que el trap quede instalado
        pm.terminate(id).unwrap();
        assert!(!group_alive(pgid));
    }

    #[test]
    fn no_quedan_nietos_del_grupo() {
        let pm = fast();
        let (id, pgid, _) = pm.spawn("test", sh("sleep 60 & sleep 60 & wait")).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        pm.terminate(id).unwrap();
        assert!(!group_alive(pgid));
    }

    #[test]
    fn shutdown_all_en_paralelo() {
        let pm = fast();
        let stubborn = "trap '' HUP TERM; while :; do sleep 0.05; done";
        let pgids: Vec<i32> = (0..3)
            .map(|_| pm.spawn("test", sh(stubborn)).unwrap().1)
            .collect();
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        pm.shutdown_all();
        // en serie serían ~3 × 600 ms
        assert!(
            t.elapsed() < Duration::from_millis(1200),
            "{:?}",
            t.elapsed()
        );
        assert_eq!(pm.len(), 0);
        assert!(pgids.iter().all(|&g| !group_alive(g)));
    }

    #[test]
    fn try_wait_detecta_salida() {
        let pm = fast();
        let (id, _, _) = pm.spawn("test", sh("exit 3")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while pm.try_wait(id).unwrap().is_none() {
            assert!(Instant::now() < deadline, "no detectó la salida");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(pm.try_wait(id).unwrap(), Some(false)); // exit 3
        pm.terminate(id).unwrap();
        assert_eq!(pm.len(), 0);
    }

    #[test]
    fn stderr_disponible() {
        use std::io::Read;
        let pm = fast();
        let mut c = sh("echo hola >&2");
        c.stderr(std::process::Stdio::piped());
        let (id, _, err) = pm.spawn("test", c).unwrap();
        let mut out = String::new();
        err.unwrap().read_to_string(&mut out).unwrap();
        assert_eq!(out, "hola\n");
        pm.terminate(id).unwrap();
    }

    #[test]
    fn clon_comparte_estado() {
        let pm = fast();
        let (id, _, _) = pm.clone().spawn("test", sh("sleep 60")).unwrap();
        assert_eq!(pm.len(), 1);
        pm.terminate(id).unwrap();
    }

    #[test]
    fn id_inexistente_es_error() {
        assert!(matches!(
            fast().terminate(42),
            Err(ProcessError::NotFound(42))
        ));
    }

    #[test]
    fn run_limited_captura_y_respeta_el_plazo() {
        let r = run_limited(
            &mut sh("echo out; echo err >&2; exit 2"),
            Duration::from_secs(5),
            64,
        )
        .unwrap();
        assert_eq!(r.status.and_then(|s| s.code()), Some(2));
        assert_eq!(
            (&r.stdout[..], &r.stderr[..]),
            (&b"out\n"[..], &b"err\n"[..])
        );

        let t = Instant::now();
        let r = run_limited(
            &mut sh("sleep 41 & sleep 41"),
            Duration::from_millis(300),
            64,
        )
        .unwrap();
        assert!(r.status.is_none());
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        let left = Command::new("pgrep")
            .args(["-f", "sleep 41"])
            .status()
            .unwrap();
        assert!(!left.success(), "quedó un hijo vivo");

        // Sin terminal de control: /dev/tty no se puede abrir.
        let r = run_limited(&mut sh("exec 3</dev/tty"), Duration::from_secs(5), 0).unwrap();
        assert!(!r.status.unwrap().success());

        // Tope de lectura sin bloquear.
        let r = run_limited(
            &mut sh("head -c 300000 /dev/zero"),
            Duration::from_secs(5),
            10,
        )
        .unwrap();
        assert_eq!(r.stdout.len(), 10);
    }
}

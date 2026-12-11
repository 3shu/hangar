//! ProcessManager: procesos administrados por Hangar, cada uno en su propio
//! grupo, con terminación ordenada del grupo completo (SIGHUP → SIGTERM → SIGKILL).

use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::process::Command;

use portable_pty::Child;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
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

#[derive(Default)]
pub struct ProcessManager {
    grace: Grace,
    procs: Mutex<HashMap<u64, Managed>>,
    next_id: AtomicU64,
}

impl ProcessManager {
    /// Inicia `cmd` como líder de un grupo nuevo. Devuelve (id, pgid).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "lo usarán túneles y transferencias (Fase 4)")
    )]
    pub fn spawn(&self, owner: &str, mut cmd: Command) -> Result<(u64, i32), ProcessError> {
        let child = cmd.process_group(0).spawn()?;
        Ok(self.adopt(owner, Box::new(child)))
    }

    /// Registra un hijo ya lanzado que lidera su propio grupo (p. ej. el de un PTY,
    /// que hace `setsid`). Devuelve (id, pgid).
    pub fn adopt(&self, owner: &str, child: BoxedChild) -> (u64, i32) {
        let pgid = child.process_id().map_or(0, |p| p as i32);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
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
    fn len(&self) -> usize {
        self.lock().len()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Managed>> {
        // un panic con el lock tomado no invalida el mapa
        self.procs.lock().unwrap_or_else(|e| e.into_inner())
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
        let (id, pgid) = pm.spawn("test", sh("sleep 60")).unwrap();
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
        let (id, pgid) = pm
            .spawn("test", sh("trap '' HUP TERM; while :; do sleep 0.05; done"))
            .unwrap();
        std::thread::sleep(Duration::from_millis(100)); // que el trap quede instalado
        pm.terminate(id).unwrap();
        assert!(!group_alive(pgid));
    }

    #[test]
    fn no_quedan_nietos_del_grupo() {
        let pm = fast();
        let (id, pgid) = pm.spawn("test", sh("sleep 60 & sleep 60 & wait")).unwrap();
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
    fn id_inexistente_es_error() {
        assert!(matches!(
            fast().terminate(42),
            Err(ProcessError::NotFound(42))
        ));
    }
}

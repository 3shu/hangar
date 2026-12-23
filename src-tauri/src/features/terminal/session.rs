//! Sesiones PTY locales: hilos dedicados de lectura y escritura con canales acotados,
//! agrupación y control de flujo (ADR-002) y ring buffer para reconstruir la vista (ADR-003).
//! El buffer contiene salida potencialmente sensible: solo en memoria, nunca en logs.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use tauri::ipc::{Channel, InvokeResponseBody, IpcResponse};

use crate::core::process::{ProcessError, ProcessManager};

/// Bytes de salida del PTY: viajan como carga binaria y en JS llegan como `ArrayBuffer`.
pub struct PtyBytes(Vec<u8>);

impl IpcResponse for PtyBytes {
    fn body(self) -> tauri::Result<InvokeResponseBody> {
        Ok(InvokeResponseBody::Raw(self.0))
    }
}

impl specta::Type for PtyBytes {
    fn definition(_: &mut specta::Types) -> specta::datatype::DataType {
        specta_typescript::define("ArrayBuffer").into()
    }
}

pub type Sink = Channel<PtyBytes>;

const BATCH_WINDOW: Duration = Duration::from_millis(16);
const BATCH_MAX: usize = 64 * 1024;
const READ_BUF: usize = 16 * 1024;
/// Bloques leídos en espera de agrupar; con READ_BUF, a lo sumo 128 KiB.
const OUT_QUEUE: usize = 8;
/// Escrituras pendientes hacia el PTY (pulsaciones o pegados).
const IN_QUEUE: usize = 256;
pub const RING_MAX: usize = 2 * 1024 * 1024;
pub const HIGH_WATER: usize = 512 * 1024;
pub const LOW_WATER: usize = 128 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("la sesión {0} no existe")]
    NotFound(u32),
    #[error("la sesión {0} ya terminó")]
    Exited(u32),
    #[error("la entrada de la sesión {0} está saturada")]
    InputFull(u32),
    #[error("pty: {0}")]
    Pty(String),
    #[error(transparent)]
    Process(#[from] ProcessError),
}

fn pty_err(e: impl std::fmt::Display) -> TerminalError {
    TerminalError::Pty(e.to_string())
}

#[derive(Default)]
struct Out {
    ring: VecDeque<u8>,
    truncated: bool,
    sink: Option<Sink>,
    unacked: usize,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    out: Mutex<Out>,
    resume: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Out> {
        self.out.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Bloquea al lector por encima de HIGH_WATER hasta bajar de LOW_WATER.
    /// Devuelve false si la sesión se cerró.
    fn wait_for_credit(&self) -> bool {
        let mut o = self.lock();
        if o.unacked >= HIGH_WATER {
            while o.unacked >= LOW_WATER && !o.closed {
                o = self.resume.wait(o).unwrap_or_else(|e| e.into_inner());
            }
        }
        !o.closed
    }

    fn emit(&self, batch: Vec<u8>) {
        let mut o = self.lock();
        if o.closed {
            return;
        }
        o.ring.extend(&batch);
        if let Some(excess) = o.ring.len().checked_sub(RING_MAX).filter(|&e| e > 0) {
            o.ring.drain(..excess);
            o.truncated = true;
        }
        let n = batch.len();
        // Bajo el mismo lock que `attach`: ni huecos ni duplicados (ADR-003).
        if let Some(sink) = &o.sink {
            if sink.send(PtyBytes(batch)).is_ok() {
                o.unacked += n;
            } else {
                o.sink = None;
            }
        }
    }
}

struct Session {
    /// Etiqueta de la ventana que la abrió: la única que puede usarla (ADR-017).
    owner: String,
    proc_id: u64,
    master: Box<dyn MasterPty + Send>,
    input: SyncSender<Vec<u8>>,
    shared: Arc<Shared>,
}

#[derive(Default)]
pub struct Terminals {
    sessions: Mutex<HashMap<u32, Session>>,
    next_id: AtomicU32,
}

impl Terminals {
    /// Lanza `cmd` en un PTY nuevo y empieza a enviar su salida a `sink`.
    /// `on_exit` se llama tras el último envío, cuando el proceso cierra el PTY.
    pub fn open(
        &self,
        owner: &str,
        pm: &ProcessManager,
        cmd: CommandBuilder,
        size: PtySize,
        sink: Sink,
        on_exit: impl FnOnce(u32) + Send + 'static,
    ) -> Result<u32, TerminalError> {
        let pair = native_pty_system().openpty(size).map_err(pty_err)?;
        let reader = pair.master.try_clone_reader().map_err(pty_err)?;
        let writer = pair.master.take_writer().map_err(pty_err)?;
        let child = pair.slave.spawn_command(cmd).map_err(pty_err)?;
        // Sin nuestra copia del esclavo, el lector recibe EOF/EIO al salir el hijo.
        drop(pair.slave);
        let (proc_id, _) = pm.adopt("terminal", child);

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let shared = Arc::new(Shared::default());
        shared.lock().sink = Some(sink);
        let (in_tx, in_rx) = sync_channel(IN_QUEUE);
        let (out_tx, out_rx) = sync_channel(OUT_QUEUE);

        let threads = || -> std::io::Result<()> {
            let sh = shared.clone();
            std::thread::Builder::new()
                .name(format!("pty-{id}-read"))
                .spawn(move || read_loop(reader, out_tx, &sh))?;
            let sh = shared.clone();
            std::thread::Builder::new()
                .name(format!("pty-{id}-flush"))
                .spawn(move || {
                    flush_loop(out_rx, &sh);
                    on_exit(id);
                })?;
            std::thread::Builder::new()
                .name(format!("pty-{id}-write"))
                .spawn(move || write_loop(writer, in_rx))?;
            Ok(())
        };
        if let Err(e) = threads() {
            shared.lock().closed = true;
            shared.resume.notify_all();
            pm.terminate(proc_id)?;
            return Err(pty_err(e));
        }

        tracing::info!(id, proc_id, "sesión de terminal abierta");
        self.lock().insert(
            id,
            Session {
                owner: owner.to_owned(),
                proc_id,
                master: pair.master,
                input: in_tx,
                shared,
            },
        );
        Ok(id)
    }

    pub fn write(&self, owner: &str, id: u32, data: Vec<u8>) -> Result<(), TerminalError> {
        let tx = self.with(owner, id, |s| s.input.clone())?;
        tx.try_send(data).map_err(|e| match e {
            TrySendError::Full(_) => TerminalError::InputFull(id),
            TrySendError::Disconnected(_) => TerminalError::Exited(id),
        })
    }

    pub fn resize(&self, owner: &str, id: u32, size: PtySize) -> Result<(), TerminalError> {
        self.with(owner, id, |s| s.master.resize(size))?
            .map_err(pty_err)
    }

    /// El frontend confirma `bytes` ya pintados por xterm.js.
    pub fn ack(&self, owner: &str, id: u32, bytes: usize) -> Result<(), TerminalError> {
        let shared = self.with(owner, id, |s| s.shared.clone())?;
        let mut o = shared.lock();
        o.unacked = o.unacked.saturating_sub(bytes);
        if o.unacked < LOW_WATER {
            shared.resume.notify_all();
        }
        Ok(())
    }

    /// Conecta un Channel nuevo (webview recreado): envía la copia del buffer y,
    /// a continuación, la salida nueva.
    pub fn attach(&self, owner: &str, id: u32, sink: Sink) -> Result<(), TerminalError> {
        let shared = self.with(owner, id, |s| s.shared.clone())?;
        let mut o = shared.lock();
        let mut snap: Vec<u8> = o.ring.iter().copied().collect();
        if o.truncated {
            // El corte pudo partir UTF-8 o una secuencia de escape: empezar en línea nueva.
            let start = snap
                .iter()
                .position(|&b| b == b'\n')
                .map_or(snap.len(), |i| i + 1);
            snap.drain(..start);
        }
        let n = snap.len();
        if n > 0 {
            sink.send(PtyBytes(snap)).map_err(pty_err)?;
        }
        o.unacked = n;
        o.sink = Some(sink);
        shared.resume.notify_all();
        Ok(())
    }

    /// Termina la sesión y su grupo de procesos, y libera el buffer.
    pub fn close(&self, owner: &str, id: u32, pm: &ProcessManager) -> Result<(), TerminalError> {
        let s = match self.lock().entry(id) {
            Entry::Occupied(e) if e.get().owner == owner => e.remove(),
            _ => return Err(TerminalError::NotFound(id)),
        };
        {
            let mut o = s.shared.lock();
            *o = Out {
                closed: true,
                ..Out::default()
            };
        }
        s.shared.resume.notify_all();
        let proc_id = s.proc_id;
        // Cierra el maestro y la entrada: el escritor envía EOF a la shell al terminar.
        drop(s);
        // ponytail: solo el grupo de la shell; los trabajos en otros grupos reciben
        // SIGHUP de la propia shell. Recorrer la sesión (sid) si aparecen huérfanos.
        match pm.terminate(proc_id) {
            Err(ProcessError::NotFound(_)) => Ok(()), // ya terminado por shutdown_all
            r => Ok(r?),
        }
    }

    /// Cierra todas las sesiones de una ventana destruida.
    pub fn close_owned(&self, owner: &str, pm: &ProcessManager) {
        let ids: Vec<u32> = self
            .lock()
            .iter()
            .filter(|(_, s)| s.owner == owner)
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            if let Err(e) = self.close(owner, id, pm) {
                tracing::warn!(id, error = %e, "no se pudo cerrar la terminal de la ventana");
            }
        }
    }

    /// Una sesión de otra ventana se trata como inexistente.
    fn with<T>(
        &self,
        owner: &str,
        id: u32,
        f: impl FnOnce(&Session) -> T,
    ) -> Result<T, TerminalError> {
        self.lock()
            .get(&id)
            .filter(|s| s.owner == owner)
            .map(f)
            .ok_or(TerminalError::NotFound(id))
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u32, Session>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, tx: SyncSender<Vec<u8>>, shared: &Shared) {
    let mut buf = vec![0u8; READ_BUF];
    while shared.wait_for_credit() {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break, // EIO: ningún proceso tiene ya el esclavo abierto
        }
    }
}

/// Agrupa hasta BATCH_WINDOW desde el primer byte o BATCH_MAX, lo que ocurra antes.
fn flush_loop(rx: Receiver<Vec<u8>>, shared: &Shared) {
    while let Ok(mut batch) = rx.recv() {
        let deadline = Instant::now() + BATCH_WINDOW;
        while batch.len() < BATCH_MAX {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(more) => batch.extend_from_slice(&more),
                Err(_) => break,
            }
        }
        shared.emit(batch);
    }
}

fn write_loop(mut writer: Box<dyn Write + Send>, rx: Receiver<Vec<u8>>) {
    for data in rx {
        if writer
            .write_all(&data)
            .and_then(|()| writer.flush())
            .is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Salida recibida por un Channel de prueba.
    #[derive(Default)]
    struct Received {
        bytes: Mutex<Vec<u8>>,
        msgs: Mutex<Vec<usize>>,
    }

    impl Received {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.bytes.lock().unwrap()).into_owned()
        }
        fn total(&self) -> usize {
            self.bytes.lock().unwrap().len()
        }
    }

    fn sink() -> (Sink, Arc<Received>) {
        let rec = Arc::new(Received::default());
        let r = rec.clone();
        let ch = Channel::new(move |body| {
            if let InvokeResponseBody::Raw(b) = body {
                r.msgs.lock().unwrap().push(b.len());
                r.bytes.lock().unwrap().extend(b);
            }
            Ok(())
        });
        (ch, rec)
    }

    fn sh(script: &str) -> CommandBuilder {
        let mut c = CommandBuilder::new("/bin/sh");
        c.args(["-c", script]);
        c
    }

    const W: &str = "term-1-1";
    const SIZE: PtySize = PtySize {
        rows: 24,
        cols: 80,
        pixel_width: 0,
        pixel_height: 0,
    };

    fn wait_until(what: &str, f: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !f() {
            assert!(Instant::now() < deadline, "timeout esperando: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn alive(pid: i32) -> bool {
        // SAFETY: señal 0 solo comprueba existencia.
        unsafe { libc::kill(pid, 0) == 0 }
    }

    #[test]
    fn eco_de_la_entrada() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        let id = t
            .open(W, &pm, sh("read l; echo \"got:$l\""), SIZE, ch, |_| {})
            .unwrap();
        t.write(W, id, b"hola\n".to_vec()).unwrap();
        wait_until("eco", || rec.text().contains("got:hola"));
        t.close(W, id, &pm).unwrap();
    }

    #[test]
    fn agrupa_la_salida_y_avisa_al_salir() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        let (tx, rx) = std::sync::mpsc::channel();
        let id = t
            .open(
                W,
                &pm,
                sh("for i in $(seq 1 2000); do echo $i; done"),
                SIZE,
                ch,
                move |id| {
                    tx.send(id).unwrap();
                },
            )
            .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(id));
        let text = rec.text();
        assert!(
            text.contains("\r\n2000\r\n"),
            "{}",
            &text[text.len() - 20..]
        );
        let msgs = rec.msgs.lock().unwrap();
        assert!(msgs.iter().all(|&n| n <= BATCH_MAX + READ_BUF));
        assert!(msgs.len() < 20, "sin agrupar: {} mensajes", msgs.len());
        drop(msgs);
        t.close(W, id, &pm).unwrap();
    }

    #[test]
    fn pausa_sin_confirmar_y_reanuda_con_ack() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        let id = t.open(W, &pm, sh("yes"), SIZE, ch, |_| {}).unwrap();
        wait_until("llegar al umbral", || rec.total() >= HIGH_WATER);
        std::thread::sleep(Duration::from_millis(200));
        let paused = rec.total();
        std::thread::sleep(Duration::from_millis(200));
        // Lo que ya estaba en cola (lector + agrupador) puede llegar; nada más.
        assert!(paused < HIGH_WATER + BATCH_MAX + (OUT_QUEUE + 1) * READ_BUF);
        assert_eq!(rec.total(), paused, "siguió leyendo sin confirmación");
        t.ack(W, id, paused).unwrap();
        wait_until("reanudar", || rec.total() > paused);
        t.close(W, id, &pm).unwrap();
    }

    /// Puerta de la Fase 1, lado Rust: 50 MB llegan completos y la cola sin confirmar
    /// nunca supera el umbral más lo ya leído. La respuesta de la UI se mide a mano.
    #[test]
    fn cincuenta_mb_completos_y_acotados() {
        const TOTAL: usize = 50_000_000;
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        let (tx, rx) = std::sync::mpsc::channel();
        // Sin `\n`: el PTY traduce `\n` a `\r\n` y alteraría la cuenta.
        let id = t
            .open(
                W,
                &pm,
                sh(&format!("head -c {TOTAL} /dev/zero | tr '\\0' a")),
                SIZE,
                ch,
                move |_| {
                    tx.send(()).unwrap();
                },
            )
            .unwrap();
        let (mut acked, mut peak) = (0, 0);
        let deadline = Instant::now() + Duration::from_secs(60);
        while rx.try_recv().is_err() {
            assert!(Instant::now() < deadline, "timeout: {acked} bytes");
            let total = rec.total();
            peak = peak.max(total - acked);
            t.ack(W, id, total - acked).unwrap();
            acked = total;
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(rec.total(), TOTAL);
        assert!(
            peak < HIGH_WATER + BATCH_MAX + (OUT_QUEUE + 1) * READ_BUF,
            "pico sin confirmar: {peak}"
        );
        t.close(W, id, &pm).unwrap();
    }

    #[test]
    fn attach_reenvia_el_buffer_recortado() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, _rec) = sink();
        // ~2.9 MiB en líneas de 10 bytes; después espera para que la sesión siga viva.
        let id = t
            .open(
                W,
                &pm,
                // `yes | head`: un bucle de shell tarda >5 s en un runner de CI cargado.
                sh("yes 123456789 | head -n 300000; echo FIN; sleep 60"),
                SIZE,
                ch,
                |_| {},
            )
            .unwrap();
        // Sin consumidor que confirme, el lector se pausaría: confirmar todo.
        let shared = t.with(W, id, |s| s.shared.clone()).unwrap();
        wait_until("FIN en el buffer", || {
            t.ack(W, id, usize::MAX).unwrap();
            let o = shared.lock();
            o.ring.iter().rev().take(64).any(|&b| b == b'F')
        });
        let (ch2, rec2) = sink();
        t.attach(W, id, ch2).unwrap();
        let got = rec2.bytes.lock().unwrap().clone();
        assert!(got.len() <= RING_MAX && got.len() > RING_MAX - 64);
        assert!(
            got.starts_with(b"123456789\r\n"),
            "empieza en línea completa"
        );
        assert!(String::from_utf8_lossy(&got).contains("FIN"));
        t.close(W, id, &pm).unwrap();
        assert!(
            shared.lock().ring.is_empty(),
            "el buffer se libera al cerrar"
        );
    }

    #[test]
    fn cerrar_no_deja_procesos() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        // zsh interactiva con control de trabajos: el `&` va a otro grupo.
        let mut cmd = CommandBuilder::new("/bin/zsh");
        cmd.args(["-f", "-i"]);
        let id = t.open(W, &pm, cmd, SIZE, ch, |_| {}).unwrap();
        t.write(W, id, b"sleep 77 & echo PID=$! .\n".to_vec())
            .unwrap();
        // El eco de la tty trae `PID=$! .`; el número viene en la salida del echo.
        let pid = || -> Option<i32> {
            rec.text()
                .split("PID=")
                // Exigir el ` .` final: un fragmento a medias (`PID=12`) daría otro pid.
                .find_map(|s| s.split_once(' ')?.0.parse().ok())
        };
        wait_until("pid del trabajo", || pid().is_some());
        let pid = pid().unwrap();
        assert!(alive(pid));
        t.close(W, id, &pm).unwrap();
        wait_until("trabajo terminado", || !alive(pid));
        assert!(matches!(
            t.write(W, id, vec![]),
            Err(TerminalError::NotFound(_))
        ));
    }

    #[test]
    fn tres_sesiones_simultaneas_sin_mezclarse() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let open: Vec<_> = (0..3)
            .map(|_| {
                let (ch, rec) = sink();
                let id = t
                    .open(W, &pm, sh("read l; echo \"got:$l\""), SIZE, ch, |_| {})
                    .unwrap();
                (id, rec)
            })
            .collect();
        for (id, _) in &open {
            t.write(W, *id, format!("soy-{id}\n").into_bytes()).unwrap();
        }
        for (id, rec) in &open {
            wait_until("eco propio", || {
                rec.text().contains(&format!("got:soy-{id}"))
            });
            for (otra, _) in open.iter().filter(|(o, _)| o != id) {
                assert!(!rec.text().contains(&format!("soy-{otra}")));
            }
        }
        for (id, _) in open {
            t.close(W, id, &pm).unwrap();
        }
        assert_eq!(pm.len(), 0);
    }

    #[test]
    fn otra_ventana_no_puede_usar_la_sesion() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let (ch, rec) = sink();
        let id = t
            .open(W, &pm, sh("read l; echo \"got:$l\""), SIZE, ch, |_| {})
            .unwrap();
        let (ch2, rec2) = sink();
        let otra = "term-1-2";
        for (op, r) in [
            ("write", t.write(otra, id, b"intruso\n".to_vec())),
            ("resize", t.resize(otra, id, SIZE)),
            ("ack", t.ack(otra, id, 1)),
            ("attach", t.attach(otra, id, ch2)),
            ("close", t.close(otra, id, &pm)),
        ] {
            assert!(matches!(r, Err(TerminalError::NotFound(_))), "{op}: {r:?}");
        }
        // La sesión sigue viva y conectada a su dueña.
        t.write(W, id, b"hola\n".to_vec()).unwrap();
        wait_until("eco", || rec.text().contains("got:hola"));
        assert_eq!(rec2.total(), 0);
        t.close(W, id, &pm).unwrap();
    }

    #[test]
    fn destruir_una_ventana_cierra_todas_sus_sesiones_y_solo_esas() {
        let (pm, t) = (ProcessManager::default(), Terminals::default());
        let open = |owner| {
            t.open(owner, &pm, sh("sleep 60"), SIZE, sink().0, |_| {})
                .unwrap()
        };
        let (a, b, ajena) = (open(W), open(W), open("main"));
        t.close_owned(W, &pm);
        for id in [a, b] {
            assert!(matches!(
                t.resize(W, id, SIZE),
                Err(TerminalError::NotFound(_))
            ));
        }
        t.resize("main", ajena, SIZE).unwrap();
        t.close("main", ajena, &pm).unwrap();
    }
}

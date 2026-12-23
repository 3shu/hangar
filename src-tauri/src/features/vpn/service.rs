//! Conexión VPN: `sudo` con Touch ID o, si no autoriza, el diálogo de contraseña de
//! `osascript` (ADR-019) elevan solo el arranque de `openvpn --daemon`; estado, credenciales y desconexión van por el socket de
//! gestión, sin privilegios. Una sola VPN activa a la vez (spec 7.3).

use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;

use super::management::{self, Event, VpnState};
use super::profile;
use crate::core::error::Msg;
use crate::platform::keychain::{self, KeychainError};
use crate::platform::network::{self, Fingerprint};

/// Servicio de Keychain; la cuenta es el id del perfil.
const KEYCHAIN_SERVICE: &str = "dev.hangar.app.vpn";
/// Un archivo `auth-user-pass` son dos líneas.
const AUTH_FILE_MAX: u64 = 4096;

/// Argumentos como `argv`, nunca interpolados: cada uno pasa por `quoted form of`.
const OSA_SCRIPT: &str = "on run argv
set cmd to \"\"
repeat with a in argv
set cmd to cmd & quoted form of (a as text) & \" \"
end repeat
do shell script cmd with administrator privileges
end run";
/// macOS limita `sun_path` a 104 bytes.
const SUN_PATH_MAX: usize = 103;
const SOCKET_WAIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Serialize, specta::Type, tauri_specta::Event)]
#[serde(rename_all = "camelCase")]
pub struct VpnStatus {
    pub state: VpnState,
    pub profile: Option<String>,
    pub detail: Option<Msg>,
}

#[derive(Debug, thiserror::Error)]
pub enum VpnError {
    #[error("ya hay una VPN activa")]
    Busy,
    #[error("el perfil {0} no existe")]
    UnknownProfile(String),
    #[error("el perfil contiene directivas no admitidas")]
    Forbidden,
    #[error("openvpn no está instalado (brew install openvpn)")]
    NoBinary,
    #[error("la ruta del socket de gestión es demasiado larga: {0}")]
    SocketPath(PathBuf),
    #[error(transparent)]
    Profile(#[from] profile::ProfileError),
    #[error(transparent)]
    Credentials(#[from] management::CredentialError),
    #[error("el archivo de credenciales debe tener usuario y contraseña en dos líneas")]
    AuthFile,
    #[error("no se puede borrar el perfil en uso")]
    InUse,
    #[error(transparent)]
    Keychain(#[from] KeychainError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Credenciales en memoria mientras dure la sesión, por si OpenVPN vuelve a
/// pedirlas al reconectar. Sin `Debug`: no deben acabar en un log.
// ponytail: en memoria y sin zeroize; la tarea de Keychain las sustituye.
pub struct Credentials {
    pub username: Option<String>,
    pub password: String,
    /// Código de un solo uso para `static-challenge`; se descarta al enviarlo.
    pub otp: Option<String>,
}

impl Credentials {
    /// Formato de `auth-user-pass`: usuario en la primera línea, contraseña en la segunda.
    fn parse(data: &[u8]) -> Result<Self, VpnError> {
        let text = std::str::from_utf8(data).map_err(|_| VpnError::AuthFile)?;
        let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
        match (lines.next(), lines.next()) {
            (Some(u), Some(p)) if !u.is_empty() && !p.is_empty() => Ok(Self {
                username: Some(u.to_owned()),
                password: p.to_owned(),
                otp: None,
            }),
            _ => Err(VpnError::AuthFile),
        }
    }

    /// Solo usuario y contraseña: el código nunca va a Keychain.
    fn encode(&self) -> Vec<u8> {
        format!(
            "{}\n{}",
            self.username.as_deref().unwrap_or(""),
            self.password
        )
        .into_bytes()
    }
}

type Notify = Arc<dyn Fn(VpnStatus) + Send + Sync>;

struct Inner {
    status: VpnStatus,
    conn: Option<UnixStream>,
    creds: Option<Credentials>,
}

pub struct Vpn {
    root: PathBuf,
    run: PathBuf,
    inner: Arc<Mutex<Inner>>,
    notify: Notify,
}

impl Vpn {
    /// `root`: perfiles importados. `run`: socket, pid y log de la sesión.
    pub fn new(
        root: PathBuf,
        run: PathBuf,
        notify: impl Fn(VpnStatus) + Send + Sync + 'static,
    ) -> Self {
        Self {
            root,
            run,
            inner: Arc::new(Mutex::new(Inner {
                status: VpnStatus {
                    state: VpnState::Disconnected,
                    profile: None,
                    detail: None,
                },
                conn: None,
                creds: None,
            })),
            notify: Arc::new(notify),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn status(&self) -> VpnStatus {
        lock(&self.inner).status.clone()
    }

    /// Perfiles importados: un directorio por perfil.
    pub fn profiles(&self) -> Vec<String> {
        let mut ids: Vec<String> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join(super::import::PROFILE_NAME).is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.'))
            .collect();
        ids.sort();
        ids
    }

    /// El id debe ser uno de los listados: impide rutas fuera de `root`.
    fn check_id(&self, id: &str) -> Result<(), VpnError> {
        if self.profiles().iter().any(|p| p == id) {
            Ok(())
        } else {
            Err(VpnError::UnknownProfile(id.to_owned()))
        }
    }

    /// Guarda en Keychain las credenciales de un archivo `auth-user-pass` (spec 7.6).
    /// El archivo original no se modifica ni se borra.
    pub fn save_credentials_file(&self, id: &str, path: &Path) -> Result<(), VpnError> {
        self.check_id(id)?;
        let meta = fs::metadata(path)?;
        if !meta.is_file() || meta.len() > AUTH_FILE_MAX {
            return Err(VpnError::AuthFile);
        }
        let creds = Credentials::parse(&fs::read(path)?)?;
        management::credential_cmds("Auth", creds.username.as_deref(), &creds.password)?;
        keychain::set(KEYCHAIN_SERVICE, id, &creds.encode())?;
        tracing::info!(id, "credenciales de la VPN guardadas en Keychain");
        Ok(())
    }

    /// Si hay credenciales guardadas para el perfil. No lee el secreto.
    pub fn has_credentials(&self, id: &str) -> Result<bool, VpnError> {
        self.check_id(id)?;
        Ok(keychain::exists(KEYCHAIN_SERVICE, id)?)
    }

    /// Olvida las credenciales guardadas del perfil; el perfil se conserva.
    pub fn forget_credentials(&self, id: &str) -> Result<(), VpnError> {
        self.check_id(id)?;
        keychain::delete(KEYCHAIN_SERVICE, id)?;
        tracing::info!(id, "credenciales de la VPN borradas de Keychain");
        Ok(())
    }

    /// Borra la copia importada y sus credenciales en Keychain; nunca el original.
    pub fn delete_profile(&self, id: &str) -> Result<(), VpnError> {
        self.check_id(id)?;
        {
            let g = lock(&self.inner);
            let active = !matches!(g.status.state, VpnState::Disconnected | VpnState::Error);
            if active && g.status.profile.as_deref() == Some(id) {
                return Err(VpnError::InUse);
            }
        }
        fs::remove_dir_all(self.root.join(id))?;
        keychain::delete(KEYCHAIN_SERVICE, id)?;
        tracing::info!(id, "perfil VPN borrado");
        Ok(())
    }

    /// `creds` escritas a mano (y `remember` para guardarlas en Keychain) o, sin
    /// contraseña, las de Keychain. `otp` acompaña a cualquiera de las dos.
    pub fn connect(
        &self,
        id: &str,
        creds: Option<Credentials>,
        otp: Option<String>,
        remember: bool,
    ) -> Result<(), VpnError> {
        self.check_id(id)?;
        let mut creds = match creds {
            Some(c) => Some(c),
            None => keychain::get(KEYCHAIN_SERVICE, id)?
                .map(|v| Credentials::parse(&v))
                .transpose()?,
        };
        if let Some(c) = &mut creds {
            c.otp = otp;
        }
        let config = self.root.join(id).join(super::import::PROFILE_NAME);
        // Se revalida al conectar: el archivo pudo cambiar desde la importación.
        if profile::parse(&fs::read_to_string(&config)?)?.is_forbidden() {
            return Err(VpnError::Forbidden);
        }
        if let Some(c) = &creds {
            // Rechaza saltos de línea antes de pedir la contraseña de administrador.
            management::credential_cmds("Auth", c.username.as_deref(), &c.password)?;
            management::credential_cmds("Auth", None, c.otp.as_deref().unwrap_or(""))?;
            if remember {
                keychain::set(KEYCHAIN_SERVICE, id, &c.encode())?;
                tracing::info!(id, "credenciales de la VPN guardadas en Keychain");
            }
        }
        let bin = crate::core::binaries::resolve("openvpn", &[]).ok_or(VpnError::NoBinary)?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.run)?;
        let sock = self.run.join("mgmt.sock");
        if sock.as_os_str().len() > SUN_PATH_MAX {
            return Err(VpnError::SocketPath(sock));
        }
        let user = std::env::var("USER").map_err(std::io::Error::other)?;

        {
            let mut g = lock(&self.inner);
            if !matches!(g.status.state, VpnState::Disconnected | VpnState::Error) {
                return Err(VpnError::Busy);
            }
            g.creds = creds;
            g.status = VpnStatus {
                state: VpnState::Connecting,
                profile: Some(id.to_owned()),
                detail: Some(Msg::VpnAwaitingAuth),
            };
            (self.notify)(g.status.clone());
        }
        let _ = fs::remove_file(&sock);
        fs::write(self.run.join("profile"), id)?;

        let args = openvpn_args(&bin, &config, &self.run, &user);
        let (inner, notify) = (self.inner.clone(), self.notify.clone());
        std::thread::Builder::new()
            .name("vpn-session".into())
            .spawn(move || {
                let result = launch(&args).and_then(|()| wait_socket(&sock));
                match result {
                    Ok(stream) => run_session(stream, &inner, &notify),
                    Err(detail) => finish(&inner, &notify, VpnState::Error, Some(detail)),
                }
            })?;
        Ok(())
    }

    /// Adopta un `openvpn` que siguió vivo tras un cierre abrupto (R1).
    pub fn reconcile(&self) {
        let Ok(stream) = UnixStream::connect(self.run.join("mgmt.sock")) else {
            return;
        };
        let id = fs::read_to_string(self.run.join("profile")).ok();
        tracing::info!(profile = ?id, "adoptando un openvpn de una sesión anterior");
        {
            let mut g = lock(&self.inner);
            g.status = VpnStatus {
                state: VpnState::Connecting,
                profile: id,
                detail: None,
            };
            (self.notify)(g.status.clone());
        }
        let (inner, notify) = (self.inner.clone(), self.notify.clone());
        let _ = std::thread::Builder::new()
            .name("vpn-session".into())
            .spawn(move || run_session(stream, &inner, &notify));
    }

    /// Vigila la red local cada segundo (ADR-010): sin red, la VPN pasa a
    /// reconectando; si la red vuelve o cambia, o el equipo despierta (R8),
    /// OpenVPN reconecta en el acto.
    pub fn watch_network(&self) {
        let (inner, notify) = (self.inner.clone(), self.notify.clone());
        let spawned = std::thread::Builder::new()
            .name("vpn-network".into())
            .spawn(move || {
                let mut prev = network::fingerprint();
                loop {
                    let (mono, wall) = (Instant::now(), SystemTime::now());
                    std::thread::sleep(Duration::from_secs(1));
                    let cur = network::fingerprint();
                    let woke = slept(wall.elapsed().unwrap_or_default(), mono.elapsed());
                    if woke {
                        tracing::info!("el equipo despertó");
                    }
                    if lock(&inner).conn.is_some() {
                        match net_action(&prev, &cur, woke) {
                            NetAction::Down => {
                                set(
                                    &inner,
                                    &notify,
                                    VpnState::Reconnecting,
                                    Some(Msg::VpnNoNetwork),
                                );
                            }
                            NetAction::Restart => {
                                tracing::info!("red nueva o reactivación: reconectando la VPN");
                                // Quita el «sin red», que ya no es cierto.
                                set(&inner, &notify, VpnState::Reconnecting, None);
                                send(&inner, "signal SIGUSR1\n");
                            }
                            NetAction::None => {}
                        }
                    }
                    prev = cur;
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "no se pudo vigilar la red");
        }
    }

    /// Pide a OpenVPN que termine. Sin privilegios: va por el socket de gestión.
    pub fn disconnect(&self) {
        let mut g = lock(&self.inner);
        match g.conn.as_mut() {
            Some(c) => {
                if let Err(e) = c.write_all(b"signal SIGTERM\n") {
                    tracing::warn!(error = %e, "no se pudo pedir la desconexión");
                }
            }
            // Aún en el diálogo de contraseña o sin sesión.
            None => tracing::info!("desconexión sin socket de gestión"),
        }
    }
}

#[derive(Debug, PartialEq)]
enum NetAction {
    None,
    /// Ya no queda ninguna interfaz con red.
    Down,
    /// La red volvió o cambió, o el equipo despertó: el túnel probablemente esté muerto.
    Restart,
}

fn net_action(prev: &Fingerprint, cur: &Fingerprint, woke: bool) -> NetAction {
    match (prev.is_empty(), cur.is_empty()) {
        (false, true) => NetAction::Down,
        (_, false) if woke || prev != cur => NetAction::Restart,
        _ => NetAction::None,
    }
}

/// Hueco mínimo entre reloj de pared y monotónico para dar por hecha una suspensión.
const SLEEP_GAP: Duration = Duration::from_secs(10);

/// En macOS `Instant` (CLOCK_UPTIME_RAW) se detiene durante la suspensión y
/// `SystemTime` no: el hueco entre ambos es el tiempo dormido. Un ajuste grande del
/// reloj también lo dispara; el coste es una reconexión de más.
fn slept(wall: Duration, mono: Duration) -> bool {
    wall.saturating_sub(mono) >= SLEEP_GAP
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opciones fijadas por la app *después* de `--config`: en OpenVPN gana la última,
/// así el perfil no puede reactivar scripts ni cambiar la gestión (ADR-001).
pub fn openvpn_args(bin: &Path, config: &Path, run: &Path, user: &str) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec![bin.into(), "--config".into(), config.into()];
    for s in ["--script-security", "1", "--management"] {
        a.push(s.into());
    }
    a.push(run.join("mgmt.sock").into());
    for s in [
        "unix",
        "--management-client-user",
        user,
        "--management-hold",
        "--management-query-passwords",
        "--daemon",
        "hangar-openvpn",
        "--writepid",
    ] {
        a.push(s.into());
    }
    a.push(run.join("openvpn.pid").into());
    a.push("--log".into());
    a.push(run.join("openvpn.log").into());
    a
}

/// `sudo` no llegó a autorizar. Sus avisos empiezan por `sudo:`; un fallo de
/// `openvpn`, ya autorizado, no debe volver a pedir permiso.
fn sudo_denied(stderr: &str) -> bool {
    stderr.lines().any(|l| l.starts_with("sudo:"))
}

/// Bloquea hasta que el usuario responde al diálogo y `openvpn` pasa a segundo plano.
fn launch(args: &[OsString]) -> Result<(), Msg> {
    // `-k`: autoriza en cada conexión, sin usar ni guardar una autorización previa.
    // `-S` con stdin vacío: nunca pide la contraseña en una terminal.
    let sudo = Command::new("/usr/bin/sudo")
        .args(["-k", "-S", "-p", "", "--"])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    match sudo {
        Ok(out) if out.status.success() => return Ok(()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            if !sudo_denied(&err) {
                return Err(Msg::VpnStartFailed {
                    text: err.trim().to_owned(),
                });
            }
            tracing::info!("sudo no autorizó; se pide la contraseña");
        }
        Err(e) => tracing::warn!(error = %e, "no se pudo ejecutar sudo"),
    }
    launch_with_password(args)
}

fn launch_with_password(args: &[OsString]) -> Result<(), Msg> {
    let out = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(OSA_SCRIPT)
        .arg("--")
        .args(args)
        .output()
        .map_err(|e| Msg::Internal {
            text: e.to_string(),
        })?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(if err.contains("-128") {
        Msg::VpnAuthCanceled
    } else {
        // La salida de openvpn va al log; aquí solo llega el error de osascript.
        Msg::VpnStartFailed {
            text: err.trim().to_owned(),
        }
    })
}

fn wait_socket(sock: &Path) -> Result<UnixStream, Msg> {
    let deadline = Instant::now() + SOCKET_WAIT;
    loop {
        match UnixStream::connect(sock) {
            Ok(s) => return Ok(s),
            Err(e) if Instant::now() >= deadline => {
                return Err(Msg::VpnNoManagement {
                    text: e.to_string(),
                });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn set(inner: &Mutex<Inner>, notify: &Notify, state: VpnState, detail: Option<Msg>) {
    let mut g = lock(inner);
    // Un error no se pisa con el EXITING que le sigue.
    if g.status.state == VpnState::Error && state == VpnState::Disconnected {
        return;
    }
    // Una reconexión dura hasta que conecta o falla. Sin red, OpenVPN alterna
    // RECONNECTING y WAIT cientos de veces por segundo: ni se emite ni se registra.
    // Los avisos propios (sin red, red de vuelta) sí pasan.
    if g.status.state == VpnState::Reconnecting
        && matches!(state, VpnState::Connecting | VpnState::Reconnecting)
        && matches!(detail, Some(Msg::Raw { .. }))
    {
        return;
    }
    // Estado y detalle de OpenVPN (nombre e IP local): sin secretos.
    tracing::info!(?state, detail = ?detail, "estado de la VPN");
    g.status.state = state;
    g.status.detail = detail;
    notify(g.status.clone());
}

fn finish(inner: &Mutex<Inner>, notify: &Notify, state: VpnState, detail: Option<Msg>) {
    set(inner, notify, state, detail);
    let mut g = lock(inner);
    g.conn = None;
    g.creds = None;
}

/// Atiende la interfaz de gestión hasta que OpenVPN cierra el socket.
fn run_session(stream: UnixStream, inner: &Mutex<Inner>, notify: &Notify) {
    let reader = match stream.try_clone() {
        Ok(r) => BufReader::new(r),
        Err(e) => {
            let m = Msg::Internal {
                text: e.to_string(),
            };
            return finish(inner, notify, VpnState::Error, Some(m));
        }
    };
    lock(inner).conn = Some(stream);
    send(inner, "state on\nstate\n");
    for line in reader.lines() {
        let Ok(line) = line else { break };
        match management::parse(&line) {
            Some(Event::Hold) => send(inner, "hold release\n"),
            Some(Event::State { state, detail }) => {
                set(inner, notify, state, Some(Msg::raw(detail)))
            }
            Some(Event::NeedPassword {
                kind,
                with_username,
                challenge,
            }) => {
                let cmds = {
                    let mut g = lock(inner);
                    g.creds.as_mut().and_then(|c| {
                        let user = with_username.then(|| c.username.as_deref().unwrap_or(""));
                        let password = if challenge {
                            // Un código solo sirve una vez: al reconectar hará falta otro.
                            management::static_challenge(&c.password, &c.otp.take()?)
                        } else {
                            c.password.clone()
                        };
                        management::credential_cmds(&kind, user, &password).ok()
                    })
                };
                match cmds {
                    Some(cmds) => send(inner, &cmds),
                    None => {
                        let m = if challenge {
                            Msg::VpnMissingCode { kind }
                        } else {
                            Msg::VpnMissingCredentials { kind }
                        };
                        set(inner, notify, VpnState::Error, Some(m));
                        send(inner, "signal SIGTERM\n");
                    }
                }
            }
            Some(Event::AuthFailed(kind)) => {
                set(
                    inner,
                    notify,
                    VpnState::Error,
                    Some(Msg::VpnCredentialsRejected { kind }),
                );
                send(inner, "signal SIGTERM\n");
            }
            Some(Event::Fatal(msg)) => set(inner, notify, VpnState::Error, Some(Msg::raw(msg))),
            None => {}
        }
    }
    finish(inner, notify, VpnState::Disconnected, None);
}

fn send(inner: &Mutex<Inner>, cmd: &str) {
    if let Some(c) = lock(inner).conn.as_mut()
        && let Err(e) = c.write_all(cmd.as_bytes())
    {
        tracing::warn!(error = %e, "escritura en la interfaz de gestión");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn vpn() -> (Vpn, mpsc::Receiver<VpnStatus>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let v = Vpn::new("/nonexistent".into(), "/nonexistent".into(), move |s| {
            let _ = tx.lock().unwrap().send(s);
        });
        (v, rx)
    }

    fn next(rx: &mpsc::Receiver<VpnStatus>) -> VpnStatus {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    /// OpenVPN falso al otro lado del socket.
    #[test]
    fn sesion_completa_con_openvpn_falso() {
        let (v, rx) = vpn();
        lock(&v.inner).creds = Some(Credentials {
            username: Some("ana".into()),
            password: "CANARIO".into(),
            otp: Some("123456".into()),
        });
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (inner, notify) = (v.inner.clone(), v.notify.clone());
        let t = std::thread::spawn(move || run_session(ours, &inner, &notify));

        let mut w = theirs.try_clone().unwrap();
        let mut r = BufReader::new(theirs);
        let mut line = || {
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            l
        };
        assert_eq!(line(), "state on\n");
        assert_eq!(line(), "state\n");
        w.write_all(b">HOLD:Waiting for hold release:0\n").unwrap();
        assert_eq!(line(), "hold release\n");
        w.write_all(b">PASSWORD:Need 'Auth' username/password\n")
            .unwrap();
        assert_eq!(line(), "username \"Auth\" \"ana\"\n");
        assert_eq!(line(), "password \"Auth\" \"CANARIO\"\n");
        // static-challenge: contraseña y código en SCRV1; el código se consume.
        w.write_all(b">PASSWORD:Need 'Auth' username/password SC:1,OTP\n")
            .unwrap();
        assert_eq!(line(), "username \"Auth\" \"ana\"\n");
        assert_eq!(
            line(),
            "password \"Auth\" \"SCRV1:Q0FOQVJJTw==:MTIzNDU2\"\n"
        );
        assert!(lock(&v.inner).creds.as_ref().unwrap().otp.is_none());
        w.write_all(b">STATE:1,CONNECTED,SUCCESS,10.8.0.6,1.2.3.4,,,\n")
            .unwrap();
        assert_eq!(next(&rx).state, VpnState::Connected);
        assert!(!format!("{:?}", v.status()).contains("CANARIO"));

        v.disconnect();
        assert_eq!(line(), "signal SIGTERM\n");
        w.write_all(b">STATE:2,EXITING,SIGTERM,,,,,\n").unwrap();
        drop(w);
        drop(r);
        t.join().unwrap();
        assert_eq!(v.status().state, VpnState::Disconnected);
        assert!(lock(&v.inner).creds.is_none(), "credenciales liberadas");
    }

    /// Sin red, OpenVPN alterna RECONNECTING y WAIT cada pocos ms: es una sola reconexión.
    #[test]
    fn la_reconexion_no_parpadea() {
        let (v, rx) = vpn();
        let put = |s, d: &str| set(&v.inner, &v.notify, s, Some(Msg::raw(d)));
        put(VpnState::Connected, "CONNECTED");
        for _ in 0..3 {
            put(VpnState::Reconnecting, "RECONNECTING");
            put(VpnState::Connecting, "WAIT");
        }
        set(
            &v.inner,
            &v.notify,
            VpnState::Reconnecting,
            Some(Msg::VpnNoNetwork),
        );
        put(VpnState::Connecting, "WAIT");
        assert_eq!(v.status().detail, Some(Msg::VpnNoNetwork));
        put(VpnState::Connecting, "AUTH");
        put(VpnState::Connected, "CONNECTED");
        let seen: Vec<_> = rx.try_iter().map(|s| s.state).collect();
        use VpnState::{Connected, Reconnecting};
        assert_eq!(seen, [Connected, Reconnecting, Reconnecting, Connected]);
    }

    #[test]
    fn sin_credenciales_termina_en_error() {
        let (v, _rx) = vpn();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let (inner, notify) = (v.inner.clone(), v.notify.clone());
        let t = std::thread::spawn(move || run_session(ours, &inner, &notify));
        let mut w = theirs.try_clone().unwrap();
        let mut r = BufReader::new(theirs);
        w.write_all(b">PASSWORD:Need 'Auth' username/password\n")
            .unwrap();
        let mut got = String::new();
        while !got.contains("signal SIGTERM") {
            r.read_line(&mut got).unwrap();
        }
        drop(w);
        drop(r);
        t.join().unwrap();
        let s = v.status();
        assert_eq!(s.state, VpnState::Error, "el EXITING posterior no lo pisa");
        assert!(matches!(s.detail, Some(Msg::VpnMissingCredentials { .. })));
    }

    #[test]
    fn opciones_de_la_app_despues_del_perfil() {
        let a = openvpn_args(
            Path::new("/b/openvpn"),
            Path::new("/d/p.ovpn"),
            Path::new("/r"),
            "ana",
        );
        let s: Vec<_> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let pos = |x: &str| s.iter().position(|y| y == x).unwrap();
        assert_eq!(s[0], "/b/openvpn");
        assert!(pos("--config") < pos("--script-security"));
        assert_eq!(s[pos("--script-security") + 1], "1");
        assert_eq!(s[pos("--management") + 1], "/r/mgmt.sock");
        assert_eq!(s[pos("--management-client-user") + 1], "ana");
    }

    #[test]
    fn acciones_ante_cambios_de_red() {
        let wifi = vec![("en0".to_owned(), "192.168.1.20".parse().unwrap())];
        let otra = vec![("en0".to_owned(), "10.0.0.5".parse().unwrap())];
        let nada = Fingerprint::new();
        assert_eq!(net_action(&wifi, &wifi, false), NetAction::None);
        assert_eq!(net_action(&wifi, &nada, false), NetAction::Down);
        assert_eq!(net_action(&nada, &nada, false), NetAction::None);
        assert_eq!(
            net_action(&nada, &wifi, false),
            NetAction::Restart,
            "vuelve la red"
        );
        assert_eq!(
            net_action(&wifi, &otra, false),
            NetAction::Restart,
            "otra red"
        );
        // R8: tras suspender, la misma red no basta; sin red sigue siendo Down.
        assert_eq!(net_action(&wifi, &wifi, true), NetAction::Restart);
        assert_eq!(net_action(&wifi, &nada, true), NetAction::Down);
        assert_eq!(net_action(&nada, &nada, true), NetAction::None);
    }

    #[test]
    fn deteccion_de_suspension() {
        let s = Duration::from_secs;
        assert!(!slept(s(1), s(1)));
        assert!(!slept(s(4), s(1)), "tick lento o ajuste NTP pequeño");
        assert!(slept(s(300), s(1)));
        assert!(!slept(s(1), s(5)), "reloj de pared hacia atrás");
    }

    #[test]
    fn solo_sin_autorizacion_se_pide_la_contrasena() {
        assert!(sudo_denied(
            "sudo: no password was provided\nsudo: a password is required\n"
        ));
        assert!(!sudo_denied("Options error: Unrecognized option\n"));
        assert!(!sudo_denied(""));
    }

    #[test]
    fn archivo_de_credenciales() {
        let c = Credentials::parse(b"ana\r\nCANARIO\r\n").unwrap();
        assert_eq!(
            (c.username.as_deref(), c.password.as_str()),
            (Some("ana"), "CANARIO")
        );
        assert_eq!(Credentials::parse(&c.encode()).unwrap().password, "CANARIO");
        for bad in [&b"solo-usuario\n"[..], b"", b"\nclave", b"\xff\xfe\nx"] {
            assert!(matches!(Credentials::parse(bad), Err(VpnError::AuthFile)));
        }
    }

    #[test]
    fn perfil_desconocido_o_con_ruta() {
        let (v, _rx) = vpn();
        for id in ["nada", "../etc", ""] {
            assert!(
                matches!(
                    v.connect(id, None, None, false),
                    Err(VpnError::UnknownProfile(_))
                ),
                "{id}"
            );
        }
    }
}

#[cfg(test)]
mod real_openvpn {
    use super::*;

    /// openvpn real sin túnel (`--dev null`), sin root. `cargo test -- --ignored real_openvpn`.
    #[test]
    #[ignore]
    fn sigterm_externo_pasa_a_desconectado() {
        let dir = std::env::temp_dir().join(format!("hangar-ovpn-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("m.sock");
        let pid = dir.join("pid");
        let Some(bin) = crate::core::binaries::resolve("openvpn", &[]) else {
            return; // sin openvpn instalado no hay nada que probar
        };
        let st = Command::new(bin)
            .args(["--dev", "null", "--management"])
            .arg(&sock)
            .args([
                "unix",
                "--management-hold",
                "--daemon",
                "hangar-test",
                "--writepid",
            ])
            .arg(&pid)
            .arg("--log")
            .arg(dir.join("log"))
            .status()
            .unwrap();
        assert!(st.success());
        let v = Vpn::new(dir.clone(), dir.clone(), |_| {});
        let stream = wait_socket(&sock).unwrap();
        let (inner, notify) = (v.inner.clone(), v.notify.clone());
        let t = std::thread::spawn(move || run_session(stream, &inner, &notify));
        std::thread::sleep(Duration::from_millis(1500));
        // Como en la prueba 1: un cambio de red reinicia OpenVPN con SIGUSR1.
        send(&v.inner, "signal SIGUSR1\n");
        std::thread::sleep(Duration::from_millis(2500));
        let state_before = v.status().state;
        let p: i32 = fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
        // SAFETY: señal a un proceso propio de la prueba.
        unsafe { libc::kill(p, libc::SIGTERM) };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !t.is_finished() && Instant::now() < deadline {
            // ponytail: sondeo de 50 ms; basta para una prueba manual.
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = fs::remove_dir_all(&dir);
        assert!(
            t.is_finished(),
            "la sesión no terminó (antes: {state_before:?})"
        );
        assert_eq!(v.status().state, VpnState::Disconnected);
    }
}

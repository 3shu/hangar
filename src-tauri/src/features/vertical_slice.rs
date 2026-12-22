//! Fase 5: el flujo completo sobre los servicios reales, contra el `sshd` del contenedor.
//! Conectar la VPN pide la contraseña de administrador (ADR-001) y queda como paso
//! manual (`docs/validacion-fase-5.md`). `cargo test --lib -- --ignored vertical_slice`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use portable_pty::PtySize;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::core::{binaries, db::Db, process::ProcessManager};
use crate::features::servers::sshd_fixture::{Sshd, keygen};
use crate::features::servers::{
    keys, reach,
    reach::Reach,
    store::{self, Environment, ServerInput, Target},
    target_and_key,
};
use crate::features::terminal::{self, session::Terminals};
use crate::features::transfers::{rsync, rsync::Direction, runner::Outcome, runner::Transfers};
use crate::features::vpn::{import, service::Vpn};

const WAIT: Duration = Duration::from_secs(15);

#[test]
#[ignore]
fn vertical_slice_contenedor() {
    // Ruta corta: el socket del maestro debe caber en `sun_path` (104 bytes).
    let dir = Path::new("/tmp").join(format!("hangar-vs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let key = keygen(&dir, "id");
    let sshd = Sshd::start(&key.with_extension("pub"));

    // `ssh` aislado del usuario: sin su config, su known_hosts ni su agente.
    fs::write(dir.join("config"), b"").unwrap();
    fs::write(dir.join("kh"), b"").unwrap();
    let ssh = dir.join("ssh");
    fs::write(
        &ssh,
        format!(
            "#!/bin/sh\nunset SSH_AUTH_SOCK\nexec /usr/bin/ssh -F '{0}/config' \
             -o 'UserKnownHostsFile={0}/kh' -o GlobalKnownHostsFile=/dev/null \"$@\"\n",
            dir.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();

    // 1. Importar un perfil OpenVPN (generado, sin secretos).
    let src = dir.join("src");
    fs::create_dir(&src).unwrap();
    fs::write(src.join("ca.crt"), "CA-FALSA").unwrap();
    fs::write(
        src.join("lab.ovpn"),
        "client\ndev tun\nproto udp\nremote 127.0.0.1 1194\nca ca.crt\n",
    )
    .unwrap();
    let vpn = Vpn::new(dir.join("vpn"), dir.join("vpn-run"), |_| {});
    let imported = import::import(&src.join("lab.ovpn"), vpn.root(), false).unwrap();
    let profile = imported
        .dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(vpn.profiles().contains(&profile), "{:?}", vpn.profiles());

    // 2. Conectar la VPN: manual (diálogo de administrador).

    // 3. Registrar llave y servidor, y comprobar conectividad.
    let db = Db::open(&dir.join("data")).unwrap();
    let kg = binaries::resolve("ssh-keygen", &[]).unwrap();
    assert!(keys::check(&kg, &key).perms_ok);
    let k = keys::insert(&db.conn(), "lab", &key, false).unwrap();
    let server = store::create(
        &db.conn(),
        ServerInput {
            name: "contenedor".into(),
            target: Target::Host {
                host: "127.0.0.1".into(),
                port: Some(sshd.port),
                user: Some("hangar".into()),
            },
            environment: Environment::Development,
            favorite: false,
            notes: String::new(),
            key_id: Some(k.id),
            vpn_profile: Some(profile),
        },
    )
    .unwrap();
    let (target, key_path) = target_and_key(&db, server.id).unwrap();
    let check = || {
        reach::check(&ssh, &target, key_path.as_deref())
            .unwrap()
            .reach
    };
    assert_eq!(check(), Reach::HostKeyUnknown);

    // 4. Terminal SSH en el PTY (maestro de ControlMaster): acepta la host key
    // y ejecuta comandos interactivos.
    let pm = ProcessManager::default();
    let terms = Terminals::default();
    let control = terminal::ssh::control_dir(&dir).unwrap();
    let mut cmd = terminal::pty_command(&ssh);
    cmd.args(terminal::ssh::ssh_args(
        &target,
        key_path.as_deref(),
        Some(&control),
    ));
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let tx = Mutex::new(tx);
    let sink = Channel::new(move |body| {
        if let InvokeResponseBody::Raw(b) = body {
            let _ = tx.lock().unwrap().send(b);
        }
        Ok(())
    });
    let size = PtySize {
        rows: 24,
        cols: 80,
        pixel_width: 0,
        pixel_height: 0,
    };
    let exited = Arc::new(Mutex::new(false));
    let ex = exited.clone();
    let term = terms
        .open("main", &pm, cmd, size, sink, move |_| {
            *ex.lock().unwrap() = true
        })
        .unwrap();
    let mut seen = String::new();
    let mut wait_for = |needle: &str| {
        let start = Instant::now();
        while !seen.contains(needle) {
            match rx.recv_timeout(WAIT.saturating_sub(start.elapsed())) {
                Ok(b) => {
                    seen.push_str(&String::from_utf8_lossy(&b));
                    terms.ack("main", term, b.len()).unwrap();
                }
                Err(_) => panic!("no apareció {needle:?}: {seen}"),
            }
        }
        seen.clear();
    };
    wait_for("authenticity of host");
    terms.write("main", term, b"yes\n".to_vec()).unwrap();
    wait_for("Permanently added");
    terms
        .write("main", term, b"echo resultado-$((6*7))\n".to_vec())
        .unwrap();
    wait_for("resultado-42"); // el prompt lleva el id hex del contenedor
    terms
        .write("main", term, b"read x; echo leido-$x\n".to_vec())
        .unwrap();
    terms.write("main", term, b"hangar\n".to_vec()).unwrap();
    wait_for("leido-hangar");
    assert_eq!(check(), Reach::Ok);

    // 5. Subir un archivo (reutiliza el maestro) y verlo desde la terminal.
    let file = dir.join("subido.txt");
    fs::write(&file, format!("contenido-{}\n", std::process::id())).unwrap();
    let rsync_bin = binaries::resolve("rsync", &[]).unwrap();
    rsync::check_version(&binaries::version(&rsync_bin).unwrap()).unwrap();
    let args = rsync::rsync_args(
        &ssh,
        &target,
        key_path.as_deref(),
        Some(&control),
        Direction::Upload,
        file.to_str().unwrap(),
        "subido.txt",
    )
    .unwrap();
    let mut cmd = Command::new(&rsync_bin);
    cmd.args(args);
    let transfers = Transfers::new(pm.clone());
    let (done_tx, done_rx) = mpsc::channel();
    transfers
        .start(1, cmd, |_| {}, move |o, b| done_tx.send((o, b)).unwrap())
        .unwrap();
    let (outcome, _) = done_rx.recv_timeout(WAIT).unwrap();
    assert_eq!(outcome, Outcome::Completed);
    terms
        .write("main", term, b"cat subido.txt\n".to_vec())
        .unwrap();
    wait_for(&format!("contenido-{}", std::process::id()));

    // 6. Cerrar todo como al salir de la app y verificar que no queda nada.
    terms.close("main", term, &pm).unwrap();
    transfers.cancel_all();
    pm.shutdown_all();
    vpn.disconnect();
    let start = Instant::now();
    while !*exited.lock().unwrap() {
        assert!(start.elapsed() < WAIT, "la terminal no terminó");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(pm.len(), 0);
    assert_eq!(
        fs::read_dir(&control).unwrap().count(),
        0,
        "quedó el socket del maestro"
    );
    // Todo proceso nuestro (`ssh`, `rsync`) lleva `dir` en sus argumentos.
    let left = Command::new("pgrep")
        .arg("-fl")
        .arg(dir.to_str().unwrap())
        .output()
        .unwrap();
    let left = String::from_utf8_lossy(&left.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert!(left.trim().is_empty(), "procesos huérfanos:\n{left}");
}

# Terminal SSH sobre el PTY — diseño corto

Roadmap Fase 3: "Terminal SSH sobre el PTY, ControlMaster, `ServerAliveInterval`" y, absorbido aquí,
"Flujo de primera conexión (host key) en terminal".

## Intención
Abrir desde el panel de servidores una pestaña de terminal con `ssh` conectado a ese servidor. La
primera conexión a un host nuevo ocurre ahí: OpenSSH muestra la huella y el usuario decide (R4).

## Decidido con el usuario
- ControlMaster **sin persistencia**: el `ssh` de la pestaña es el maestro; al cerrarla se cierra la
  conexión compartida. Todo queda bajo el ProcessManager. `ControlPersist` se reconsidera con
  transferencias/túneles.
- Botón "Abrir terminal" en el servidor, destacado cuando la comprobación devuelve `hostKeyUnknown`.

## Enfoques
- A (elegido): sin persistencia. Simple, sin procesos fuera del ProcessManager; 2FA repetido entre
  sesiones no simultáneas.
- B: `ControlPersist=10m`. Reutiliza entre pestañas y operaciones; deja un maestro demonizado que
  hay que cerrar con `ssh -O exit`. Aplazado.

## Diseño (llamadas mías, salvo lo anterior)
- Rust: comando `terminal_open_ssh(server_id, cols, rows, output) -> u32`. Lee target y llave con
  `target_and_key`, resuelve `ssh` con el BinaryResolver y abre el PTY con `Terminals::open`, el mismo
  entorno que la shell local.
- Argumentos (función pura probada): `-o ControlMaster=auto -o ControlPath=<dir>/%C
  -o ControlPersist=no -o ServerAliveInterval=15 -o ServerAliveCountMax=3` + `target_args(t, key)`. Sin `BatchMode`,
  sin tocar `StrictHostKeyChecking`, sin agent forwarding.
- ControlPath: `/tmp/hcm-<uid>/%C` (carpeta 0700, nuestra y no enlace). El `$TMPDIR` de macOS (48 bytes)
  no cabe: 48 + 1 + 40 + 17 supera los 104 de `sun_path`. Si no cabe o la carpeta no es nuestra, se omiten
  las opciones de ControlMaster y se registra un aviso: la conexión funciona sin compartir.
- `ControlPersist=no` explícito: anula un `ControlPersist` de `~/.ssh/config`.
- Consecuencias aceptadas de la decisión A: con dos pestañas al mismo host, cerrar la maestra con × corta la
  otra; escribir `exit` en la maestra la deja abierta (OpenSSH espera a las sesiones multiplexadas) hasta
  que se cierran las demás. `%C` no incluye la llave: dos servidores con mismo host, puerto y usuario y
  distinta llave comparten maestro (misma cuenta).
- **Pendiente tras el MVP (decidido con el usuario, 2026-12-11):** pasar a `ControlPersist` corto (5–10 s).
  Comprobado en Docker: el `exit` de cualquier pestaña cierra solo esa, las demás siguen y el maestro
  en segundo plano se apaga solo tras cerrarse la última. Hoy, cerrar con × la pestaña maestra corta las
  demás (observado en la app).
- La comprobación (`server_check`) no usa ControlMaster: sigue siendo una conexión real e
  independiente.
- Frontend: `TermSession.openSsh(host, serverId)`. El panel pide la pestaña al workspace con un
  evento del DOM (`hangar:open-ssh`); la pestaña lleva el nombre del servidor (tras recargar el
  webview vuelve a número).
- VPN: no bloquea; el aviso de política ya está en el panel y `ssh` falla visiblemente en la pestaña.
- `hostKeyChanged`: sin botón destacado; OpenSSH rechaza la conexión y el usuario lo ve.

## Fuera
`ControlPersist`, reconexión (R8), distinción visual por ambiente, confirmación al cerrar con proceso
en primer plano.

## Verificación
Pruebas de los argumentos y del límite del ControlPath; prueba `#[ignore]` con el contenedor `sshd`
que abre la sesión en un PTY y ve el prompt de huella. La interfaz queda para revisión humana.

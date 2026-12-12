# Túneles SSH — diseño corto

Roadmap Fase 4: "Túneles `-L`/`-R`/`-D` con ProcessManager". Spec 7.4. Puerta: túnel a una base de
datos funcionando, sin pérdida de procesos.

## Intención
Guardar túneles asociados a un servidor, levantarlos y bajarlos desde Hangar y ver su estado real.
Los que el usuario deja activos se levantan solos al abrir la app y se recuperan si se caen.

## Decidido con el usuario
- Todos los servidores con túneles autentican con llave o agente, sin contraseña ni 2FA: el túnel
  corre sin terminal (`BatchMode=yes`).
- Un proceso `ssh -N` por túnel (enfoque A).
- Los túneles que quedaron activos se levantan solos al abrir Hangar.

## Enfoques
- **A (elegido): un `ssh -N` por túnel** bajo el ProcessManager. Aislamiento total y estado exacto
  por túnel; cuesta una conexión SSH por túnel, irrelevante en uso personal.
- B: un `ssh` por servidor con todos sus reenvíos. Una conexión, pero tocar un túnel reinicia los
  demás y un puerto ocupado tumba el grupo.
- C: `ssh -O forward` sobre el ControlMaster de la terminal. El túnel muere al cerrar la pestaña;
  innecesario sin 2FA.

## Diseño (llamadas mías, salvo lo anterior)
- **Datos (migración 4):** `tunnels(id, server_id → servers ON DELETE RESTRICT, name UNIQUE, kind
  ∈ local|remote|dynamic, listen_port, target_host, target_port, enabled)`. `target_*` nulos solo
  en `dynamic` (CHECK). `enabled` es el estado deseado. Borrar un servidor con túneles falla con
  un error claro, como con las llaves.
- **Validación:** puertos 1–65535; `target_host` con la misma regla que los hostnames de servidores.
  Puertos < 1024 en `listen_port` se rechazan (no corremos como root).
- **Argumentos (función pura probada):** `-N -o BatchMode=yes -o ExitOnForwardFailure=yes
  -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -o ControlMaster=no -o ControlPath=none`, el
  reenvío y `target_args(t, key)`.
  - local: `-L 127.0.0.1:<listen>:<target_host>:<target_port>`
  - dynamic: `-D 127.0.0.1:<listen>`
  - remote: `-R <listen>:<target_host>:<target_port>` (el servidor escucha en su loopback salvo
    que su `GatewayPorts` diga otra cosa).
  - Siempre loopback local: nunca se expone un puerto a la red. `ControlPath=none` evita que un
    `ControlMaster` de `~/.ssh/config` convierta el túnel en maestro o lo cuelgue de otra conexión.
    Sin `StrictHostKeyChecking` tocado: un host desconocido falla y se avisa de abrir antes la
    terminal (R4).
- **Conflicto de puerto:** antes de lanzar `-L`/`-D`, `TcpListener::bind(127.0.0.1:listen)` y se
  suelta. Si falla, estado `failed` con "puerto ocupado". La carrera restante la cubre
  `ExitOnForwardFailure`.
- **Estados:** `stopped`, `starting`, `active`, `retrying { attempt, error }`, `failed { error }`.
  `active` cuando el reenvío está listo. Señal propuesta: `-o LogLevel=VERBOSE` y la línea
  `Authenticated to` de stderr, más 1 s sin morir (para que `ExitOnForwardFailure` actúe);
  **el constructor debe confirmar contra el contenedor `sshd`** qué línea sirve para `-R`, y si no,
  usar para `-L`/`-D` un connect al puerto local. `error` es la última línea útil de stderr,
  clasificada con `reach::classify`.
- **Supervisión:** un hilo por túnel activo. Si `ssh` muere y `enabled` sigue en 1:
  - host key desconocida o cambiada, autenticación fallida, puerto ocupado → `failed`, sin reintento;
  - cualquier otra causa → `retrying` con espera 1, 2, 4… hasta 60 s. Tras haber estado `active`,
    la espera vuelve a 1 s.
  - Esto cubre la suspensión sin detector propio: `ServerAlive` mata la conexión muerta en ≤ 45 s y
    el reintento la levanta. También una VPN requerida que aún no conecta: reintenta hasta que
    haya ruta.
- **ProcessManager:** el túnel se lanza con `spawn` (grupo propio, cierre HUP→TERM→KILL). Hace falta
  poder esperar el fin del proceso y leer su stderr; el constructor añade lo mínimo para ello.
  **Requiere revisión humana (procesos).**
- **Ciclo de vida:** al arrancar la app, se lanzan los túneles con `enabled = 1`. Iniciar pone
  `enabled = 1` y lanza; Detener pone `enabled = 0` y termina. Salir de la app los termina con
  `shutdown_all` sin tocar `enabled`. Editar o borrar exige el túnel detenido.
- **Comandos:** `tunnel_list` (con estado), `tunnel_create`, `tunnel_update`, `tunnel_delete`,
  `tunnel_start`, `tunnel_stop`. Evento `TunnelStatus { id, state }`.
- **Interfaz:** sección "Túneles" dentro de cada servidor del panel: nombre, `localhost:5432 →
  db:5432`, punto de estado, Iniciar/Detener, editar/borrar. Formulario con tipo, puerto local y
  destino; el destino se oculta en `dynamic`.
- **Logs:** `tracing` con id, servidor y transición de estado; nunca el comando completo con la
  ruta de la llave más allá de lo que ya se registra hoy.

## Fuera
Menu Bar (Fase 6), `GatewayPorts`/bind a interfaces distintas de loopback, túneles sin servidor
guardado, varios reenvíos en un túnel, confirmación en Production (llega con rsync).

## Verificación
Pruebas de argumentos, validación y del conflicto de puerto; migración. Prueba `#[ignore]` con el
contenedor `sshd`: `-L` hacia un puerto del contenedor responde, matar el `ssh` provoca reintento y
`tunnel_stop` no deja procesos. Puerta manual: túnel a una base de datos real.

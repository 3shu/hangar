# Hangar

## Especificación v2: decisiones técnicas, riesgos, alcance y roadmap

**Estado:** Revisión de la definición inicial (v1)\
**Plataforma objetivo:** macOS (Apple Silicon), versión mínima propuesta: macOS 13\
**Tipo de aplicación:** Escritorio + barra de menú\
**Enfoque:** Local-first, modular y extensible\
**Método de desarrollo:** Desarrollo asistido con Claude Code\
**Alcance de uso:** Exclusivamente local, con archivos `.pem` y `.ovpn` propios del usuario

------------------------------------------------------------------------

## 0. Resumen de cambios respecto a v1

| # | Cambio | Motivo |
|---|--------|--------|
| 1 | Roadmap reordenado: terminal y VPN se validan primero mediante spikes | Son los dos mayores riesgos técnicos y estaban al final |
| 2 | Estimación ajustada a 5-7 meses a tiempo parcial | 6-8 semanas no es realista con VPN privilegiada, terminal, transferencias y empaquetado firmado |
| 3 | Nueva sección de riesgos con decisiones abiertas y fallbacks | OpenVPN requiere privilegios; contradice "no ejecutar como root" |
| 4 | Servidores: `ssh -G` como fuente de verdad de la configuración SSH | Evita duplicar y desincronizar `~/.ssh/config` |
| 5 | Transferencias del MVP: solo rsync sobre SSH | El CLI `sftp` es débil para progreso y cancelación |
| 6 | Túneles SSH suben al MVP | Uso diario con bases de datos |
| 7 | Terminal: backpressure, scrollback y escape sequences definidos | Eran huecos de diseño |
| 8 | ControlMaster para reutilizar conexiones SSH | Mejor rendimiento y experiencia con 2FA |
| 9 | Resolución de binarios y entorno del PTY | Las apps GUI no heredan el `PATH` de la shell |
| 10 | Arquitectura por features (vertical slices), traits solo donde hay varias implementaciones | Reducir código de pegamento en un proyecto de una persona |
| 11 | Estrategia de pruebas, CI, firma y notarización | No estaban definidas |
| 12 | Criterios de aceptación medibles y presupuestos de rendimiento | Los criterios de v1 no eran verificables |
| 13 | Flujo de trabajo con Claude Code (CLAUDE.md, tareas pequeñas, pruebas primero) | Reduce regresiones y decisiones sin documentar |
| 14 | Nombre del producto: Hangar (antes Developer Toolkit) | Decisión del autor |
| 15 | Gestión local de llaves `.pem` y perfiles `.ovpn` definida (sección 7.6) | Uso exclusivamente local con archivos propios |

------------------------------------------------------------------------

## 1. Visión del proyecto

Hangar es una aplicación personal para macOS que centraliza las operaciones habituales del entorno de desarrollo: conexiones VPN, servidores, terminales SSH, túneles, transferencias de archivos y repositorios Git.

No reemplaza OpenVPN, OpenSSH, Git ni rsync. Actúa como capa de integración y control sobre herramientas existentes y probadas.

### Diferenciador

Existen alternativas maduras para cada área por separado (clientes SSH, clientes VPN, gestores de transferencias). El valor de este producto está en la **relación entre las piezas**: un servidor sabe qué VPN necesita, qué proyecto lo usa y qué ambiente es; con una acción se conecta la VPN, se verifica el servidor y se abre la terminal. Esta relación guía las prioridades: lo que no refuerza este flujo se pospone.

### Principios

-   **Local-first:** sin backend remoto.
-   **Modular:** módulos con límites claros.
-   **Rápida:** atajos, launcher y barra de menú.
-   **Segura:** secretos en macOS Keychain; ninguno en texto plano.
-   **Transparente:** estados, errores y progreso visibles.
-   **Un solo motor:** la ventana principal, el menú y el launcher comparten los mismos servicios Rust.
-   **No reinventar:** la configuración SSH existente es la fuente de verdad; la aplicación la lee, no la copia.

------------------------------------------------------------------------

## 2. Decisiones técnicas

### 2.1 Decisiones confirmadas (sin cambios)

| Área | Decisión |
|------|----------|
| Plataforma | macOS, Apple Silicon |
| Interfaces | Aplicación de escritorio + Menu Bar |
| Desktop framework | Tauri 2 |
| Frontend | React + TypeScript |
| Backend local | Rust + Tokio |
| Persistencia | SQLite |
| Secretos | macOS Keychain |
| VPN inicial | OpenVPN CLI |
| SSH | OpenSSH del sistema |
| PTY | portable-pty |
| Terminal UI | xterm.js |
| Control de versiones | Git CLI |

### 2.2 Decisiones nuevas o modificadas

| Área | Decisión | Nota |
|------|----------|------|
| Transferencias (MVP) | rsync sobre SSH | SFTP propio queda fuera del MVP |
| Túneles SSH | `ssh -L` / `-R` / `-D` gestionados por ProcessManager | Sube al MVP |
| Configuración SSH | `ssh -G <alias>` para obtener la configuración efectiva | La base de datos guarda metadatos, no host/puerto/usuario duplicados cuando existe alias |
| Reutilización de conexiones | `ControlMaster`/`ControlPath` | `ControlPath` corto (el socket Unix tiene un límite de longitud de ruta, alrededor de 104 bytes en macOS) |
| Generación de tipos | `tauri-specta` o `ts-rs` | Evita contratos Rust/TypeScript desincronizados |
| Acceso a SQLite | `rusqlite` con migraciones versionadas, modo WAL | Más simple para empezar que un ORM; verificar la herramienta de migraciones elegida |
| Keychain | Crate `keyring` o API nativa | Verificar la versión vigente |
| Errores | `thiserror` en módulos, `anyhow` en los bordes | Un tipo de error serializable hacia el frontend |
| Logging | `tracing` + `tracing-appender` con rotación | Con capa de redacción de secretos |
| Estructura del crate | Un solo crate, organizado por features | Sin separación `domain/application/infrastructure` por módulo |
| Instancia única | Plugin single-instance de Tauri | Evita dos motores compitiendo por procesos y base de datos |
| Versión mínima de macOS | macOS 13 (propuesta) | Requerida por `SMAppService` para el helper privilegiado |

> Los nombres de crates y plugins deben verificarse contra la documentación vigente al iniciar cada fase. Este documento no los fija como definitivos.

------------------------------------------------------------------------

## 3. Riesgos y decisiones abiertas

### R1. OpenVPN requiere privilegios (riesgo alto)

OpenVPN necesita privilegios para crear la interfaz `utun`, las rutas y el DNS. Esto contradice el requisito de no ejecutar la aplicación como root. La aplicación debe seguir ejecutándose como usuario normal; solo el componente que lanza OpenVPN necesita elevación.

**Opciones:**

| Opción | Descripción | Ventajas | Riesgos |
|--------|-------------|----------|---------|
| A. Helper privilegiado | Daemon registrado con `SMAppService`, comunicación XPC, validación de la firma del cliente | Es la forma correcta y segura | Requiere Developer ID, estructura de bundle específica y código nativo (Swift/Objective-C) o bindings |
| B. LaunchDaemon instalado con script | Instalación única con `sudo`, comunicación por socket Unix con permisos restringidos | Más simple; aceptable para uso personal | Menos seguro si el socket no autentica al cliente |
| C. Elevación por diálogo | `osascript ... with administrator privileges` en cada conexión | Rápido para prototipar | Solicita contraseña en cada conexión; solo prototipo |

**Recomendación:** prototipar con C en el spike, decidir mediante un ADR y evolucionar a A (o B si A resulta desproporcionado para uso personal).

**Reglas independientemente de la opción:**

-   Usar la interfaz de gestión (`--management`) mediante socket Unix con permisos restringidos para estados, credenciales y desconexión. No parsear stdout como mecanismo principal.
-   No dejar credenciales en archivos; entregarlas por la interfaz de gestión desde Keychain.
-   Validar el `.ovpn` al importarlo: rechazar o exigir confirmación explícita para directivas que ejecutan código (`up`, `down`, `route-up`, `tls-verify`, `plugin`, `script-security`, `management`, `learn-address`, entre otras).
-   Almacenar el perfil importado en el directorio de datos de la aplicación con permisos restrictivos (el `.ovpn` puede contener certificados y claves en línea).
-   Al iniciar, reconciliar el estado: detectar un OpenVPN que haya quedado activo tras un cierre abrupto.

### R2. El `PATH` de las aplicaciones GUI no incluye Homebrew

Una aplicación lanzada desde Finder no encuentra `/opt/homebrew/bin`. Se define un **BinaryResolver**:

-   Rutas candidatas: `/usr/bin`, `/opt/homebrew/bin`, `/usr/local/bin` y rutas configuradas por el usuario.
-   Verificación de existencia, permisos de ejecución y versión (`--version`).
-   Pantalla de diagnóstico en Ajustes: qué binario se usa para `ssh`, `rsync`, `git`, `openvpn`.
-   Entorno del PTY explícito: `TERM=xterm-256color`, `COLORTERM=truecolor`, locale UTF-8, shell de login del usuario.

### R3. rsync del sistema en macOS

macOS incluye un rsync antiguo (2.6.9) o `openrsync`, según la versión, y no admite las mismas opciones que rsync 3.x (por ejemplo, `--info=progress2`). Se debe verificar el comportamiento en la versión de macOS utilizada. Decisión provisional: exigir rsync 3.x de Homebrew y detectarlo con el BinaryResolver; si no está presente, mostrar un mensaje claro.

### R4. Autenticación SSH no interactiva

Las transferencias, túneles y comprobaciones no tienen terminal. Con `BatchMode=yes` fallan ante contraseñas, passphrases o host keys nuevas.

**Decisión para el MVP:**

-   Se asume autenticación por clave con `ssh-agent` (`AddKeysToAgent`, `UseKeychain` en la configuración SSH del usuario).
-   La **primera conexión a un host nuevo se hace siempre en una pestaña de terminal**, donde OpenSSH muestra la huella y el usuario decide. Las operaciones no interactivas requieren que el host ya esté en `known_hosts`; si no lo está, se informa y se ofrece abrir una terminal.
-   Se reutiliza la conexión con ControlMaster para que terminal, transferencias y túneles no repitan la autenticación (útil con 2FA).

### R5. Llaves `.pem` y perfiles `.ovpn` locales

Son archivos sensibles que el usuario ya posee. OpenSSH rechaza llaves con permisos amplios; un `.ovpn` puede depender de archivos externos o de rutas relativas. Las reglas de manejo están en la sección 7.6. Principio: la aplicación nunca lee, registra ni sube el contenido de estos archivos, y nunca borra los originales.

### R6. Backpressure y rendimiento del streaming del PTY

Los Channels de Tauri no resuelven por sí solos el control de flujo. Ver sección 6.2.

### R7. Firma, notarización y Keychain

El helper privilegiado y los ACL de Keychain dependen de una identidad de firma estable. Cambiar de identidad entre builds provoca solicitudes repetidas de permisos. Se define la identidad de firma al inicio de la fase 2.

### R8. Suspensión, reactivación y cambios de red

Tras suspender el equipo, las sesiones SSH y la VPN pueden quedar muertas. Se usa `ServerAliveInterval`/`ServerAliveCountMax`, detección de eventos de suspensión/reactivación y cambios de red, y el estado "reconectando" se implementa de forma real, no ficticia.

------------------------------------------------------------------------

## 4. Alcance

### 4.1 MVP

| Módulo | Incluye |
|--------|---------|
| VPN | Importar `.ovpn` validado, conectar/desconectar, estados, credenciales en Keychain, verificación de conectividad |
| Servidores | CRUD, ambiente, favorito, VPN requerida, importación de alias de `~/.ssh/config`, comprobación de conectividad |
| Terminal | Local y SSH, varias sesiones en pestañas, resize, cierre controlado, estado visible |
| Túneles SSH | Crear, listar, detener túneles locales/remotos/dinámicos |
| Transferencias | Upload/download con rsync, progreso, cancelación, historial |
| Repositorios | Registro y escaneo, estado, fetch/pull/push, abrir en VS Code, abrir terminal en el directorio |
| Menu Bar | Estado VPN, favoritos, sesiones activas, acciones rápidas |
| Quick Launcher | Búsqueda de servidores, proyectos y acciones |
| Activity Center | Historial básico con retención |
| Ajustes | Diagnóstico de binarios, atajo global, exportación/importación de configuración |

### 4.2 Después del MVP

-   Paneles divididos, perfiles de terminal, snippets, temas.
-   SFTP propio (librería SSH) y explorador de dos paneles.
-   Drag & drop y sincronización bidireccional.
-   Integración con tmux.
-   Workflow Engine.
-   Soporte de otros clientes VPN.

### 4.3 Fuera de alcance

-   Editor remoto de archivos, IA para comandos, monitoreo en tiempo real, sincronización entre dispositivos, multiusuario, despliegues complejos, persistencia de terminales tras cerrar la aplicación (para eso, tmux en el servidor).

------------------------------------------------------------------------

## 5. Arquitectura

### 5.1 Principios

-   Organización **por feature**, no por capa técnica repetida en cada módulo.
-   Los traits se definen solo donde existen o se prevén varias implementaciones reales (`VpnProvider`, `TransferProvider`) o para sustituir dependencias en pruebas (ejecución de procesos).
-   La interfaz recibe eventos; no hace polling.
-   El frontend no controla procesos del sistema; solo invoca comandos validados.
-   Las operaciones largas son asíncronas, cancelables y con timeout.
-   Cada proceso tiene propietario, entidad de dominio asociada y ciclo de vida explícito.

### 5.2 Estructura de carpetas propuesta

``` text
hangar/
├── CLAUDE.md                      # Reglas del proyecto para Claude Code
├── src/                           # Frontend React + TypeScript
│   ├── app/
│   ├── components/{ui,layout,terminal,feedback}/
│   ├── features/{dashboard,vpn,servers,terminal,tunnels,
│   │             transfers,repositories,activity,settings}/
│   ├── hooks/  lib/  stores/  styles/
│   └── bindings/                  # Tipos generados desde Rust (no editar)
│
├── src-tauri/
│   ├── src/
│   │   ├── main.rs  lib.rs
│   │   ├── core/                  # AppState, errores, eventos, ProcessManager,
│   │   │                          # BinaryResolver, logging con redacción
│   │   ├── features/
│   │   │   ├── vpn/               # modelo, servicio, adaptador openvpn, comandos
│   │   │   ├── servers/
│   │   │   ├── terminal/          # PTY, sesiones, streaming
│   │   │   ├── tunnels/
│   │   │   ├── transfers/
│   │   │   ├── repositories/
│   │   │   └── activity/
│   │   ├── platform/              # Keychain, tray, atajos globales, eventos de suspensión
│   │   └── storage/               # SQLite, migraciones, repositorios de datos
│   ├── migrations/
│   ├── capabilities/
│   └── tauri.conf.json
│
├── helper/                        # Helper privilegiado (si se adopta la opción A o B)
├── scripts/
├── docs/{architecture,security,development,roadmap,adr}/
└── tests/{integration,fixtures}/
```

Un único crate Rust hasta que exista una necesidad real de compilación, reutilización o aislamiento. El helper privilegiado es un binario aparte por definición.

### 5.3 Servicios centrales

-   **ProcessManager:** inicio, supervisión, terminación ordenada (SIGHUP, luego SIGTERM, luego SIGKILL con plazos), grupos de procesos, PID, estado, timeouts y limpieza. Sin procesos huérfanos.
-   **BinaryResolver:** ver R2.
-   **EventDispatcher:** eventos de estado hacia el frontend (VPN, sesiones, transferencias).
-   **ActivityService:** registro de eventos relevantes con retención configurable.
-   **SleepWakeMonitor:** suspensión, reactivación y cambios de red (R8).

------------------------------------------------------------------------

## 6. Terminal integrada

### 6.1 Modelo conceptual

-   **Workspace:** espacio de trabajo de terminales.
-   **Tab:** contenedor visual.
-   **Session:** proceso PTY real.

Una pestaña no comparte PTY con otra. Duplicar una conexión crea una sesión nueva.

### 6.2 Streaming y backpressure

-   La lectura y escritura del PTY son bloqueantes: se ejecutan en hilos dedicados, no en el executor de Tokio, y se comunican con canales **acotados**.
-   La salida se **agrupa** antes de enviarse (ventana de 8 a 16 ms y tamaño máximo por bloque).
-   Se envían bytes, no texto, para no partir secuencias UTF-8. Verificar en la documentación vigente de Tauri si el Channel admite carga binaria sin serialización JSON; si no, medir base64 con batching. Evitar arrays JSON de números.
-   Control de flujo con confirmación: el frontend informa qué se ha procesado (callback de `write` de xterm.js) y Rust pausa la lectura al superar un umbral alto, reanudando al bajar de uno bajo.
-   Si un consumidor es demasiado lento, se aplica la política documentada (pausar la lectura del PTY; nunca crecer sin límite).

### 6.3 Scrollback y ciclo de vida

**Decisión provisional:** mantener montadas las instancias de xterm.js mientras la sesión exista (ocultas al cambiar de pestaña) y añadir un **ring buffer acotado en Rust** para poder reconstruir la vista si el webview se recrea. El buffer tiene tamaño máximo y se descarta al cerrar la sesión. Se documenta que contiene datos potencialmente sensibles y que no se persiste a disco ni se registra en Activity Center.

-   Cambiar de pestaña no cierra la sesión.
-   Cerrar una pestaña termina su proceso (con confirmación si hay un proceso en primer plano).
-   Ocultar o cerrar la ventana principal no termina las sesiones; el motor Rust vive con la aplicación.
-   Salir de la aplicación termina los procesos administrados.
-   Si SSH termina, se conserva la salida hasta cerrar la pestaña.
-   Una conexión perdida se muestra como perdida; nunca se restaura de forma ficticia.

### 6.4 Seguridad de la salida remota

-   Desactivar o pedir confirmación para escritura al portapapeles mediante OSC 52.
-   Validar y confirmar la apertura de enlaces detectados.
-   Ignorar o sanear secuencias que modifican el título de la ventana de forma engañosa.
-   CSP estricta en el webview.

### 6.5 Distinción visual por ambiente

La pestaña y una franja de la terminal muestran el ambiente del servidor (Development, Staging, Production) con color y etiqueta. Para Production se pide confirmación en acciones sensibles definidas por la aplicación (no se intercepta lo que el usuario escribe en la terminal).

### 6.6 IPC

``` text
terminal.create_session   terminal.write          terminal.resize
terminal.close_session    terminal.get_sessions   terminal.get_session
terminal.rename_session   terminal.clear_buffer
```

Los comandos validan sus argumentos. Los eventos generales de Tauri se reservan para notificaciones de estado, no para streaming de alto volumen.

------------------------------------------------------------------------

## 7. SSH, servidores, túneles y transferencias

### 7.1 Servidores

-   El servidor guarda: nombre, alias de `~/.ssh/config` **o** host/puerto/usuario (si no hay alias), identidad opcional, ambiente, VPN requerida, proyecto, favorito, notas.
-   Cuando hay alias, la configuración efectiva se obtiene con `ssh -G <alias>` y no se copia a la base de datos.
-   Se ofrece importar alias existentes de `~/.ssh/config`. La aplicación no modifica ese archivo sin acción explícita del usuario.
-   `ProxyJump` y bastiones se soportan delegando en la configuración SSH.

### 7.2 Construcción de comandos

-   Los argumentos se pasan como lista (`Command::arg`), nunca por concatenación ni shell.
-   Se validan hostnames, puertos, rutas y destinos de transferencia.
-   No se desactiva `StrictHostKeyChecking`. Se respeta `known_hosts`.
-   Opciones de robustez: `ServerAliveInterval=15`, `ServerAliveCountMax=3`.
-   El agent forwarding no se activa por defecto.

### 7.3 Política de VPN

-   Una sola VPN activa a la vez en el MVP.
-   Si un servidor requiere una VPN distinta de la activa, se informa y se pide confirmación antes de cambiar.
-   Un servidor no cambia la VPN de forma silenciosa.

### 7.4 Túneles

-   Tipos: local (`-L`), remoto (`-R`) y dinámico (`-D`).
-   Se ejecutan bajo el ProcessManager, con estado visible, puerto local verificado (detectar conflicto antes de iniciar) y cierre limpio.
-   Pueden asociarse a un servidor y mostrarse en Menu Bar.

### 7.5 Transferencias (MVP)

-   rsync sobre SSH, con progreso, cancelación e historial.
-   Un trabajo de transferencia tiene estado persistido (en cola, en curso, completado, fallido, cancelado).
-   Validación previa: servidor conocido, host conocido, conectividad y espacio/rutas válidas.
-   Reanudación y concurrencia configurable quedan para después del MVP.

### 7.6 Llaves `.pem` y perfiles `.ovpn` (uso local)

La aplicación trabaja exclusivamente con archivos que el usuario ya posee en su equipo. No hay carga a servicios remotos ni sincronización.

**Llaves `.pem`**

-   Dos modos de registro: **referencia** (por defecto: se guarda la ruta; el archivo no se mueve ni se copia) o **importación** (se copia a un directorio de la aplicación con permisos 0700 y archivo 0600).
-   OpenSSH rechaza llaves privadas con permisos amplios. La aplicación verifica los permisos (0600 o 0400) y ofrece corregirlos solo con confirmación explícita.
-   Se valida el formato (encabezado de llave privada) y si está protegida con passphrase. El contenido no se almacena en SQLite, logs ni memoria persistente.
-   Uso con `-i <ruta>` y `-o IdentitiesOnly=yes`, para evitar el error de demasiados intentos de autenticación cuando el agente tiene varias llaves.
-   La passphrase, si existe, se gestiona mediante ssh-agent y Keychain de macOS (`ssh-add` con la opción de Keychain; la opción exacta varía según la versión de macOS y debe verificarse). La aplicación no guarda passphrases en su base de datos.
-   El usuario SSH es obligatorio al usar `.pem`. Los valores por defecto dependen de la imagen del servidor (por ejemplo `ec2-user` o `ubuntu` en AWS) y la aplicación no los adivina.
-   Al eliminar un servidor o una llave del inventario **nunca** se borra el archivo original. Solo se borra la copia importada, con confirmación.
-   Advertencia si la ruta está en una carpeta sincronizada (iCloud Drive, Dropbox u otras) o en un directorio con acceso amplio.

**Perfiles `.ovpn`**

-   Un `.ovpn` puede incluir certificados en línea o referenciar archivos externos (`ca`, `cert`, `key`, `tls-auth`, `auth-user-pass`). Con rutas relativas, el perfil deja de funcionar si se mueve.
-   Al importar, el perfil y los archivos referenciados se copian al directorio de la aplicación (0700/0600) y las rutas se resuelven de forma absoluta dentro de esa carpeta. El original no se modifica.
-   Si el perfil apunta a un archivo `auth-user-pass` con credenciales en texto plano, se ofrece migrarlas a Keychain y no usar ese archivo.
-   Si la llave del perfil tiene passphrase, se entrega mediante la interfaz de gestión desde Keychain.
-   Se aplican las validaciones de directivas peligrosas descritas en R1.

------------------------------------------------------------------------

## 8. Seguridad

Requisitos obligatorios:

1.  Ningún secreto en texto plano (contraseñas, tokens, claves privadas, credenciales VPN).
2.  Secretos en macOS Keychain; la base de datos guarda solo referencias.
3.  La aplicación no se ejecuta como root. La elevación se limita al helper de VPN.
4.  Sin interpolación de shell ni comandos por concatenación.
5.  Validación de argumentos de todos los comandos Tauri y de destinos de transferencia.
6.  Verificación de host keys SSH sin desactivar controles.
7.  Capacidades Tauri mínimas por ventana (la ventana del launcher no necesita las mismas que la principal).
8.  Procesos y handles internos no se exponen al frontend.
9.  Validación de directivas peligrosas al importar `.ovpn` (ver R1).
10. Redacción de secretos en logs con **pruebas automatizadas** (secreto "canario" que nunca debe aparecer).
11. Confirmación explícita en operaciones destructivas o sobre Production.
12. Timeouts y cancelación en operaciones largas.
13. Buffers acotados y backpressure.
14. CSP estricta y sin carga de contenido remoto en el webview.
15. Contenido de terminales no persistido por defecto.

Recomendaciones (no obligatorias):

-   Permisos restrictivos en el directorio de datos de la aplicación.
-   Considerar el cifrado de la base de datos si se almacenan metadatos especialmente sensibles (los hostnames y usuarios son metadatos de infraestructura; FileVault protege el disco en reposo).

Nota: las implicaciones regulatorias o de cumplimiento dependen del entorno donde se use la herramienta. Este documento define controles técnicos; no constituye una evaluación legal.

------------------------------------------------------------------------

## 9. Modelo de datos

SQLite en modo WAL, con migraciones versionadas y copia de seguridad previa a migraciones destructivas.

| Tabla | Datos principales |
|-------|-------------------|
| `projects` | Nombre, ruta local, fechas |
| `repositories` | Proyecto, ruta, remote URL |
| `vpn_profiles` | Nombre, ruta del perfil importado, referencia a Keychain, preferencias |
| `servers` | Nombre, alias SSH o host/puerto/usuario, ambiente, favorito, notas |
| `server_vpn_requirements` | Servidor, perfil VPN requerido |
| `server_projects` | Relación servidor-proyecto |
| `tunnels` | Servidor, tipo, puertos, estado deseado |
| `transfers` | Servidor, origen, destino, estado, bytes, timestamps, error |
| `terminal_sessions` | Metadatos (nombre, servidor, inicio, fin, código de salida). Sin contenido |
| `activity_logs` | Módulo, acción, estado, fecha, entidad relacionada. Con retención configurable |
| `settings` | Preferencias, rutas de binarios, atajos |
| `workflows` / `workflow_runs` | Posteriores al MVP |

Reglas:

-   Los secretos no se guardan en SQLite.
-   PTY, procesos y canales son recursos en memoria; no se serializan ni se restauran como sesiones.
-   **Exportación e importación** de configuración (sin secretos, llaves `.pem` ni perfiles `.ovpn`; solo metadatos y rutas) como mecanismo de respaldo y migración entre equipos, dado que no hay sincronización. Las llaves y los perfiles se respaldan por separado.
-   Retención de `activity_logs` configurable (por ejemplo, 90 días) con limpieza periódica.

------------------------------------------------------------------------

## 10. Requisitos no funcionales y presupuestos

Valores iniciales a calibrar durante el desarrollo.

| Aspecto | Objetivo inicial |
|---------|------------------|
| Apertura del launcher (ventana precalentada) | < 150 ms desde el atajo |
| Latencia de eco de teclado en terminal | < 50 ms percibida |
| UI durante salida masiva | Respuesta a entrada < 100 ms mientras se imprimen 50 MB |
| Consumo en reposo | CPU < 1 % y memoria a definir tras medir una línea base |
| Detección de caída de VPN | Cambio de estado visible en < 5 s |
| Cierre de la aplicación | Cero procesos hijos administrados tras la salida |
| Arranque en frío | < 2 s hasta ventana usable (a calibrar) |

Otros: logs con rotación, `tracing` con niveles, informe local de errores, accesibilidad básica (navegación por teclado) y textos preparados para español/inglés.

------------------------------------------------------------------------

## 11. Estrategia de pruebas, CI y distribución

### 11.1 Pruebas

| Nivel | Qué cubre |
|-------|-----------|
| Unitarias (Rust) | Construcción de argumentos SSH/rsync, parser de `.ovpn`, redacción de logs, máquinas de estado |
| Integración | ProcessManager (inicio, cancelación, limpieza), PTY, base de datos y migraciones |
| Fixtures con Docker/Colima | Contenedor `sshd` para pruebas reales de SSH, rsync, túneles y host keys |
| Adaptadores falsos | `VpnProvider` simulado para probar estados sin privilegios |
| Frontend | Pruebas de componentes y del hook de terminal |
| Manuales guiadas | VPN real, suspensión/reactivación, cambio de red |

Nota: Colima y Docker Desktop pueden comportarse distinto en redes y puertos publicados; las pruebas deben documentar con cuál se ejecutan.

### 11.2 CI

-   GitHub Actions con runner de macOS para compilar, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, lint y pruebas del frontend.
-   Las pruebas con VPN real no se ejecutan en CI.

### 11.3 Distribución

-   Uso personal en dos Mac: firma con un certificado Apple Development gratuito y hardened runtime, sin notarización ni actualizador (ADR-008).
-   La identidad de firma debe ser estable (R7).
-   Para uso personal se puede iniciar con builds locales; el helper privilegiado por `SMAppService` requiere firma correcta para probarse de forma realista.

------------------------------------------------------------------------

## 12. Desarrollo con Claude Code

### 12.1 Reglas del proyecto (`CLAUDE.md`)

Se recomienda incluir en `CLAUDE.md`:

-   Contexto del producto, stack, estructura de carpetas y decisiones de este documento.
-   Comandos de verificación: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, lint y pruebas del frontend.
-   Reglas de seguridad de la sección 8 (sin shell, sin secretos, argumentos como lista).
-   Convenciones: errores con `thiserror`, sin `unwrap()` fuera de pruebas, logs con `tracing`, sin `println!`.
-   Proponer un ADR antes de decisiones de arquitectura.
-   No inventar APIs: ante duda sobre un crate o una API de Tauri, consultar la documentación vigente.
-   Nunca leer, imprimir ni registrar el contenido de llaves `.pem`, perfiles `.ovpn` o credenciales. Las pruebas usan fixtures generados (por ejemplo con `ssh-keygen`), nunca archivos reales.

### 12.2 Flujo de trabajo recomendado

1.  Una tarea pequeña por sesión, con criterio de aceptación escrito antes.
2.  Pruebas primero para ProcessManager, parser de `.ovpn` y redacción de logs.
3.  Verificación (`fmt`, `clippy`, pruebas) obligatoria antes de cada commit.
4.  Commits pequeños y descriptivos; un ADR por decisión relevante.
5.  `.gitignore` con `*.pem`, `*.ovpn` y `*.key`, y un hook de pre-commit que bloquee secretos.
6.  Revisión humana obligatoria de todo cambio que toque procesos, privilegios, Keychain, capacidades de Tauri o manejo de llaves.

------------------------------------------------------------------------

## 13. Roadmap reordenado

Estado: `[x]` hecho, `[ ]` pendiente. Se actualiza en cada PR.

**Supuesto:** 10 a 15 horas semanales. **Estimación total:** 5 a 7 meses (20 a 28 semanas). Cada fase termina con una **puerta de salida**: si no se cumple, no se avanza.

### Fase 0. Preparación (1-2 semanas) ✅

- [x] Repositorio, `CLAUDE.md`, toolchain (Rust, Node, pnpm), proyecto Tauri 2 + React + TypeScript.
- [x] CI inicial, `tracing`, tipo de error común, generación de tipos con `tauri-specta` o `ts-rs`.
- [x] `.gitignore` y hook de pre-commit contra secretos (`*.pem`, `*.ovpn`).
- [x] Decisión de identidad de firma (ADR-008).
- [ ] Cuenta de Apple Developer (antes de la Fase 2, ver ADR-008).

- [x] **Puerta:** la aplicación abre, un comando Rust devuelve un tipo generado a React y CI está en verde.

### Fase 1. Spike A: terminal local y ProcessManager (3 semanas) ✅

- [x] ProcessManager mínimo (inicio, terminación ordenada, limpieza).
- [x] PTY local con `portable-pty`, hilos de lectura/escritura, canales acotados.
- [x] xterm.js + FitAddon, resize con debounce, múltiples sesiones en pestañas.
- [x] Streaming con batching y control de flujo (6.2).
- [x] Prueba de salida masiva y de cierre sin procesos huérfanos.
- [x] BinaryResolver y entorno del PTY.

- [x] **Puerta:** tres terminales simultáneas, 50 MB de salida sin bloquear la UI, resize correcto, cierre sin procesos huérfanos.

### Fase 2. Spike B: VPN con privilegios (3-4 semanas) ✅

- [x] Parser y validación de `.ovpn`, e importación con copia de archivos referenciados (7.6).
- [x] Prototipo de conexión con elevación por diálogo (opción C) y `--management`.
- [x] Máquina de estados (desconectado, conectando, conectado, reconectando, error).
- [x] Credenciales en Keychain entregadas por la interfaz de gestión.
- [x] Reconciliación al iniciar y detección de caída (ADR-010).
- [x] **ADR:** elección entre helper A, B o mantener C para uso personal (ADR-001: C).
- [x] ~~Implementación del helper elegido si es A o B.~~ No aplica (ADR-001).

- [x] **Puerta:** conectar y desconectar una VPN real, detectar caída en menos de 5 s, sin credenciales en disco, ADR firmado.

### Fase 3. Servidores y terminal SSH (3 semanas) ✅

- [x] SQLite, migraciones y repositorios de datos.
- [x] CRUD de servidores, importación de alias, `ssh -G`.
- [x] Registro de llaves `.pem` (referencia o importación, verificación de permisos, `IdentitiesOnly`).
- [x] Comprobación de conectividad y política de VPN.
- [x] Terminal SSH sobre el PTY, ControlMaster, `ServerAliveInterval`.
- [x] Flujo de primera conexión (host key) en terminal.
- [x] Distinción visual por ambiente (pestaña y franja). La confirmación en Production llega con las primeras acciones sensibles (rsync, Fase 4).
- [x] Suspensión/reactivación (R8): reconexión de la VPN al despertar (ADR-010) y `ServerAlive` en SSH.

- [x] **Puerta:** abrir una sesión SSH real contra el contenedor `sshd` y un servidor real, respetando `known_hosts`, con estado correcto tras suspender el equipo.

### Fase 4. Túneles y transferencias (3 semanas) ✅

- [x] Túneles `-L`/`-R`/`-D` con ProcessManager.
- [x] rsync upload/download, progreso, cancelación, historial.
- [x] Validación de rutas y destinos (caracteres de control, longitud, confirmación si una descarga sobrescribe).

- [x] **Puerta:** transferencia con progreso y cancelación limpia; túnel a una base de datos funcionando; ninguna pérdida de procesos.

### Fase 5. Validación del vertical slice (1-2 semanas) ✅

Flujo completo:

1.  Importar un perfil OpenVPN.
2.  Conectar la VPN.
3.  Registrar un servidor y comprobar conectividad.
4.  Abrir una terminal SSH y ejecutar comandos interactivos.
5.  Subir un archivo.
6.  Cerrar todo y verificar que no queda ningún proceso.

- [x] Prueba automatizada de los pasos 1 y 3 a 6 (`vertical_slice_contenedor`, ver `docs/validacion-fase-5.md`).
- [x] Recorrido manual con la VPN real (paso 2 y flujo completo en la app).

- [x] **Puerta:** el flujo pasa de forma repetible, con pruebas automatizadas donde sea posible.

### Fase 6. Repositorios, Menu Bar y Launcher (3-4 semanas) ✅

- [x] Registro y escaneo de repositorios, estado, fetch/pull/push, abrir en VS Code y terminal (ADR-011, `docs/validacion-fase-6.md`).
- [x] Tray, ventana compacta, política de activación de macOS (aplicación de barra de menú) y plugin de instancia única (ADR-013, `docs/validacion-fase-6.md`).
- [x] Atajo global (`⌘ + Shift + K`, configurable) y ventana de launcher precalentada (ADR-014, `docs/validacion-fase-6.md`).
- [x] Búsqueda de servidores, proyectos y acciones (ADR-014).

- [x] **Puerta:** el launcher cumple el presupuesto de apertura; el menú permite conectar la VPN y abrir una sesión sin abrir el dashboard.

### Fase 7. Activity Center, estabilización y empaquetado (3-4 semanas) 🟡 en curso

- [x] Activity Center con redacción y retención (ADR-015, `docs/validacion-fase-7.md`).
- [x] Exportación/importación de configuración (ADR-016, `docs/validacion-fase-7.md`).
- [ ] Pruebas de integración completas, pruebas de redacción de secretos, endurecimiento de capacidades Tauri.
- [x] Rediseño de la ventana principal: servidor, "En curso" y secciones siempre a la vista (ADR-020).
- [x] Firma estable con Apple Development. Notarización y actualizador, descartados para uso personal (ADR-008).
- [ ] Uso diario real durante al menos una semana, con registro de fallos.

**Puerta:** todos los criterios de la sección 14 se cumplen.

### Fase 8. Post-MVP

Paneles divididos, snippets, SFTP/explorador, tmux, Workflow Engine, drag & drop.

------------------------------------------------------------------------

## 14. Criterios de aceptación del MVP

| Área | Criterio verificable |
|------|----------------------|
| VPN | Conectar y desconectar un perfil OpenVPN real; caída detectada en menos de 5 s; reconciliación correcta tras cierre abrupto |
| Credenciales | Tras conectar, una búsqueda de la contraseña en la base de datos, logs y directorio de datos no produce resultados |
| Importación `.ovpn` | Un perfil con `up` o `script-security` es rechazado o requiere confirmación explícita |
| Perfiles con archivos externos | Mover o renombrar el `.ovpn` original no rompe la conexión (se importó una copia completa) |
| Llaves `.pem` | Un servidor con `.pem` conecta; con permisos 0644 la aplicación lo detecta y ofrece corregirlo; eliminar el servidor no borra el archivo original |
| Servidores | Alta, edición y baja; configuración efectiva coincide con `ssh -G`; sin duplicar datos cuando hay alias |
| Terminal | Tres sesiones simultáneas; 50 MB de salida sin que la UI supere 100 ms de respuesta; resize correcto; sin procesos huérfanos al cerrar pestaña |
| SSH | `known_hosts` respetado; un cambio de host key bloquea la conexión y se informa |
| Túneles | Crear y detener un túnel local; puerto en uso detectado antes de iniciar |
| Transferencias | Subir y descargar archivo y directorio; progreso visible; cancelación sin dejar procesos |
| Git | Estado, fetch, pull y push correctos en un repositorio real |
| Menu Bar | Conectar VPN y abrir una sesión desde el menú sin abrir la ventana principal |
| Launcher | Apertura < 150 ms con ventana precalentada; encuentra servidores, proyectos y acciones |
| Persistencia | Configuración y metadatos se conservan tras reiniciar; exportación e importación funcionan |
| Seguridad | Prueba con secreto canario: no aparece en logs ni en la base de datos |
| Procesos | Tras salir de la aplicación, `pgrep` no encuentra procesos `ssh`, `rsync` ni `openvpn` administrados por ella |
| Ciclo de vida | Tras suspender y reactivar el equipo, el estado de VPN y sesiones es correcto, sin mostrar sesiones muertas como conectadas |
| Estabilidad | Ocultar la ventana principal no interrumpe sesiones ni transferencias |

------------------------------------------------------------------------

## 15. ADRs pendientes

| ADR | Decisión | Fase |
|-----|----------|------|
| 001 | Mecanismo de privilegios para OpenVPN (A, B o C) | 2 |
| 002 | Transporte de bytes del PTY (Channel binario vs base64) | 1 |
| 003 | Estrategia de scrollback (xterm montado + ring buffer) | 1 |
| 004 | Generación de tipos (`tauri-specta` vs `ts-rs`) | 0 |
| 005 | Acceso a SQLite y herramienta de migraciones | 3 |
| 006 | Versión mínima de macOS | 0 |
| 007 | rsync obligatorio de Homebrew o compatibilidad con el del sistema | 4 |

------------------------------------------------------------------------

## 16. Referencias técnicas

-   Tauri 2: https://v2.tauri.app/
-   portable-pty: https://docs.rs/portable-pty/latest/portable_pty/
-   xterm.js: https://xtermjs.org/docs/
-   OpenSSH: https://www.openssh.com/manual.html
-   OpenVPN (interfaz de gestión): https://openvpn.net/community-resources/management-interface/
-   Tokio: https://tokio.rs/
-   SQLite: https://www.sqlite.org/docs.html

------------------------------------------------------------------------

## 17. Resumen de la dirección del producto

Hangar unifica VPN, servidores, terminales SSH, túneles, transferencias y repositorios sobre un único motor Rust compartido por la ventana principal, la barra de menú y el launcher.

La prioridad es **validar primero lo más riesgoso**: la terminal con streaming controlado y la VPN con privilegios. Después se construyen los módulos de servidores, túneles y transferencias, se valida el flujo integral y finalmente se añaden repositorios, menú, launcher y estabilización.

**Principio rector:** construir un motor de operaciones confiable y modular, medir cada fase con criterios verificables y ofrecer después una experiencia rápida y consistente sobre él.

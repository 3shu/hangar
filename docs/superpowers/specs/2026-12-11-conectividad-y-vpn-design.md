# Comprobación de conectividad y política de VPN (Fase 3) — diseño corto

**Por qué:** roadmap Fase 3; spec §7.1 (VPN requerida), §7.3 (política), R4 (no interactivo, host key en terminal). El usuario pide una comprobación **completa y real**.

**Objetivo:** cada servidor puede requerir un perfil VPN; un botón "Comprobar" hace una conexión SSH real sin interacción y dice exactamente qué falla.

**No objetivos:** abrir la terminal SSH, ControlMaster, reconexión automática.

**Anti-objetivos:** cambiar la VPN sin un clic explícito; aceptar host keys automáticamente; desactivar `StrictHostKeyChecking`; bloquear la UI.

## Enfoques
- **`ssh -o BatchMode=yes … exit` (elegido):** prueba DNS, red, ProxyJump, `known_hosts` y autenticación, igual que la terminal.
- TCP connect a hostname:puerto: rápido, pero no ve ProxyJump, host keys ni autenticación. Descartado por el usuario ("completa y real").

## Diseño
- Migración 3: `servers.vpn_profile TEXT` (id de carpeta del perfil, opcional). Los comandos de alta/edición verifican que el perfil exista; si se borra después, la UI muestra "perfil inexistente".
- `ssh_config::target_args(t, key)` compartido por `ssh -G` y la comprobación.
- Comprobación: `ssh -o BatchMode=yes -o ConnectTimeout=5 [-i llave -o IdentitiesOnly=yes] [-p/-l] -- destino exit`, stdin null, plazo total 20 s (luego se mata). Resultado: `ok`, `hostKeyUnknown` (ofrece terminal), `hostKeyChanged` (alerta), `authFailed`, `timeout`, `refused`, `unresolved`, `other`, con la primera línea útil de stderr y la duración.
- Comando `async` con `spawn_blocking`: la UI no se congela.
- Política (frontend, función pura): sin requisito → nada; requerida = activa y conectada → ok; si no, aviso "Requiere VPN X (activa: Y)" y botón "Cambiar a X" que desconecta Y, espera `disconnected` y conecta X con las credenciales de Keychain. Si faltan credenciales/OTP, indica usar la barra de VPN. La comprobación sigue disponible aunque la VPN no coincida.
- Pruebas reales: contenedor `sshd` (Docker) para ok / host key desconocida / autenticación fallida; `127.0.0.1:1` para rechazada; `.invalid` para no resuelto. Las de Docker son `#[ignore]` (CI macOS no tiene Docker).

**Criterio de aceptación:** contra el contenedor, la comprobación distingue host key desconocida, autenticación fallida y ok; sin la VPN requerida se ve el aviso y nada cambia sin clic.

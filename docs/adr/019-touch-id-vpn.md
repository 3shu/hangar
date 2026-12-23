# ADR-019: Touch ID para arrancar OpenVPN

**Estado:** Aceptado (Fase 7, 2026-12-23). Modifica el arranque del ADR-001; el resto sigue vigente.

## Contexto
Cada conexión pide autorización de administrador con `osascript`, cuyo diálogo solo acepta contraseña. El usuario quiere poder usar la huella o la contraseña, y que se pida siempre, en cada conexión.

## Decisión
1. **Primero, `sudo -k -S -p "" -- <openvpn> <args…>`** con `Command::arg` y stdin vacío. Con `pam_tid` activo, macOS muestra la ventana de Touch ID aunque la app no tenga terminal (comprobado en macOS 26.7).
   - `-k` ignora la autorización guardada y no guarda la nueva: se pide en cada conexión.
   - `-S` con stdin vacío evita que `sudo` pida la contraseña en la terminal de `tauri dev`. Hangar nunca ve ni maneja la contraseña del Mac.
2. **Si `sudo` no autoriza, el diálogo de `osascript` del ADR-001.** Cubre un Mac sin Touch ID configurado, la tapa cerrada y la huella cancelada.
3. **Un fallo de `openvpn` ya autorizado no vuelve a pedir permiso.** Se distingue porque los avisos de `sudo` empiezan por `sudo:`.

Touch ID se activa una vez en cada Mac, a mano; la app no toca `/etc/pam.d`:

```sh
sed 's/^#auth/auth/' /etc/pam.d/sudo_local.template | sudo tee /etc/pam.d/sudo_local
```

## Alternativas descartadas
- **Helper con `SMAppService` o LaunchDaemon:** dejan un servicio root instalado (ADR-001).
- **Regla `NOPASSWD` en sudoers:** conectaría sin pedir nada, y el usuario quiere que se pida.

## Consecuencias
- Activar `pam_tid` afecta a todos los `sudo` del Mac, no solo a Hangar. Se deshace borrando `/etc/pam.d/sudo_local`.
- Cancelar la ventana de la huella abre la de contraseña; para desistir hay que cancelar las dos.
- Si el usuario tuviera una regla `NOPASSWD` propia, `sudo` no preguntaría.

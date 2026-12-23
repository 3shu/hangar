# ADR-018: Una conexión SSH por terminal

**Estado:** Aceptado (Fase 7, 2026-12-22).

## Contexto
Las terminales SSH usaban `ControlMaster=auto`: la primera pestaña de un servidor era la dueña de la conexión y las siguientes se colgaban de ella. La prueba `dos_pestanas_contenedor` mostró que, al cerrar la primera, la segunda se corta («Shared connection to … closed»). El usuario pierde una sesión que no ha cerrado.

rsync reutiliza la conexión de la terminal (ADR-007) para no repetir la autenticación, y no puede pedir passphrase ni 2FA porque usa `BatchMode=yes`.

## Decisión
1. **Las terminales usan `ControlMaster=yes`.** La primera ofrece su conexión en el socket, como antes. Las siguientes ven que el socket existe y abren una conexión propia. Comprobado con el OpenSSH del sistema contra el contenedor.
2. **rsync no cambia:** `ControlMaster=no` con el mismo `ControlPath`. Usa la conexión de la primera terminal si existe y, si no, conecta por su cuenta.
3. **Los sockets abandonados se borran.** Con `auto`, `ssh` borra un socket sin dueño; con `yes`, no, y dejaría de compartirse la conexión hasta borrarlo a mano. `control_dir` borra los sockets que rechazan la conexión antes de cada uso.

## Alternativas descartadas
- **Un maestro independiente por servidor:** una sola autenticación y las transferencias sobreviven a las pestañas, pero hay que mostrar la huella, la passphrase y el 2FA fuera de la terminal. Se reconsidera si los servidores piden 2FA.
- **Quitar ControlMaster del todo:** más simple, pero rsync dejaría de funcionar con llaves con passphrase fuera del agente y con 2FA.

## Consecuencias
- Cada terminal se autentica por separado.
- La segunda terminal muestra una línea informativa de `ssh`: «ControlSocket … already exists, disabling multiplexing». No se oculta, porque bajar `LogLevel` escondería también errores reales.
- **Limitación conocida:** una transferencia que usa la conexión de una terminal depende de ella, y cerrarla la interrumpe. Con `--partial`, repetir la transferencia aprovecha lo ya copiado.
- Al cerrar la primera terminal, las demás no pasan a compartir su conexión: rsync conecta por su cuenta hasta que se abra otra.

# ADR-001: Mecanismo de privilegios para OpenVPN

**Estado:** Aceptado (Fase 2, 2026-12-11). Se revisa si la app llega a distribuirse o si pedir la contraseña en cada conexión resulta molesto en el uso diario.

**Revisión (2026-12-11):** se mantiene la opción C. Pedir la contraseña del Mac en cada conexión se acepta a cambio de no dejar un servicio root permanente; las credenciales de la VPN sí se recuerdan en Keychain y ya no se piden.

**Modificado por el [ADR-019](019-touch-id-vpn.md) (2026-12-23):** el arranque intenta antes `sudo` con Touch ID; el diálogo de contraseña queda como alternativa.

## Contexto
OpenVPN necesita root para crear la interfaz `utun`, las rutas y el DNS (R1). La app no corre como root. Hangar es de uso personal, en dos Mac del autor, sin publicar, y no hay cuenta de Apple Developer (ADR-008): la opción A (helper con `SMAppService`) necesita una firma Developer ID para probarse de forma realista.

## Decisión
**Opción C: elevación por diálogo en cada conexión.** Solo el arranque de `openvpn` se eleva; todo lo demás va por la interfaz de gestión, sin privilegios.

- **Arranque:** `osascript` con `do shell script … with administrator privileges`. Los argumentos **no se interpolan** en el código AppleScript: se pasan como `argv` (`osascript -e '<script fijo>' -- <bin> <args…>`) y el script construye la línea con `quoted form of` para cada elemento. El script es una constante del código.
- **Binario:** ruta absoluta resuelta por el BinaryResolver. Homebrew instala `openvpn` en `sbin` (`/opt/homebrew/sbin`), que hay que añadir a sus rutas.
- **Opciones que fija la app, nunca el perfil:** `--config <perfil importado>`, `--daemon`, `--management <socket> unix`, `--management-client-user <usuario>`, `--management-hold`, `--management-query-passwords`, `--writepid` en el directorio de datos. `--script-security 1` (sin scripts externos).
- **Estado, credenciales y desconexión** por el socket de gestión (`state on`, `username`/`password`, `signal SIGTERM`). El socket es Unix, en el directorio de datos (0700) y solo accesible para el usuario de la app. Desconectar no pide contraseña.
- **Reconciliación:** al iniciar, si el socket responde, hay un `openvpn` vivo de una sesión anterior: se adopta o se ofrece desconectarlo.

## Alternativas descartadas
- **A. Helper con `SMAppService` y XPC:** la forma correcta para distribuir, pero exige Developer ID y código nativo; desproporcionado para dos Mac personales.
- **B. LaunchDaemon instalado con script:** evita la contraseña en cada conexión, pero deja un servicio root permanente cuyo socket tendríamos que autenticar nosotros. Es la evolución natural si C resulta molesto.

## Consecuencias
- **DNS:** en macOS, OpenVPN no aplica el DNS que envía el servidor sin un script `up` (Tunnelblick usa uno). Con `--script-security 1` las rutas funcionan, pero los nombres internos no resuelven. Si un perfil real lo necesita, se resuelve en un ADR aparte (p. ej. un script propio de la app, fijo y fuera del perfil, ejecutado como root).
- macOS pide la contraseña de administrador en cada conexión (Touch ID no está disponible en este diálogo).
- `openvpn` corre como root con un perfil que ha pasado la validación de directivas (R1); `--script-security 1` impide que ejecute scripts aunque el perfil los declare.
- Con firma ad-hoc (`tauri dev`), Keychain puede volver a pedir permiso tras cada rebuild para las credenciales de la VPN. La app compilada usa una firma estable (ADR-008).
- En la segunda máquina, una app sin firmar copiada llega con cuarentena: compilarla allí o quitarla con `xattr -dr com.apple.quarantine Hangar.app`.

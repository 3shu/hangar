# Validación del vertical slice (Fase 5)

## Automatizada

```sh
cd src-tauri && for i in 1 2 3; do cargo test --lib -- --ignored vertical_slice || break; done
```

Necesita Docker (`colima start`). Recorre sobre los servicios reales los pasos 1 y 3 a 6:
importa un perfil generado, registra la llave y el servidor del contenedor `sshd`,
comprueba la conectividad (host key desconocida y después `Ok`), abre la terminal SSH y
acepta la host key, ejecuta comandos interactivos, sube un archivo con rsync por el
maestro de ControlMaster, lo lee desde la terminal, cierra todo y verifica que no quedan
procesos, sockets ni entradas en el ProcessManager.

## Manual (paso 2 y flujo completo en la app)

Conectar la VPN pide la contraseña de administrador (ADR-001), así que este recorrido se
hace a mano con `pnpm tauri dev` y una VPN real:

1. [ ] Importar el perfil `.ovpn` real.
2. [ ] Conectar la VPN: pasa a *conectado*.
3. [ ] Registrar un servidor detrás de la VPN (con su perfil requerido) y comprobar
       la conectividad: `Ok`.
4. [ ] Abrir la terminal SSH y ejecutar comandos interactivos (`top`, `vim`, `Ctrl+C`).
5. [ ] Subir un archivo: progreso hasta 100 % y entrada *completada* en el historial.
6. [ ] Cerrar la terminal, desconectar la VPN y salir de la app (`⌘Q`). Después:

   ```sh
   pgrep -fl 'hangar-openvpn|hcm-|rsync'   # no debe imprimir nada
   ls /tmp/hcm-$(id -u)                     # vacía
   ```

Repetir el recorrido al menos dos veces.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | Flujo completo con VPN real; `pgrep` y `/tmp/hcm-<uid>` vacíos al salir. Prueba automatizada 3/3. |

# ADR-010: Detección de caída de la VPN

**Estado:** Aceptado (Fase 2, 2026-12-11).

## Contexto
La spec pide que una caída de la VPN se vea en menos de 5 s (secciones 10 y 14). OpenVPN solo detecta por sí mismo un servidor que no responde con `ping-restart`, que suele empujar el servidor con valores de 60 a 120 s. Bajarlo desde el cliente no sirve: el `ping` de OpenVPN es unidireccional, así que un `ping-restart` corto reiniciaría el túnel cada vez que el servidor estuviera callado.

## Decisión
Se distinguen tres caídas:

1. **OpenVPN termina** (fallo, `kill`, error fatal): el socket de gestión se cierra y el estado cambia al instante. Ya cubierto.
2. **Se pierde la red local** (Wi-Fi caída, cable fuera, suspensión): un hilo consulta cada segundo las IPv4 de las interfaces con `getifaddrs`. Si no queda ninguna interfaz física con IPv4, el estado pasa a **reconectando** ("sin red"). Si la red vuelve o cambia (otra Wi-Fi, otra IP), se envía `signal SIGUSR1` por la interfaz de gestión para que OpenVPN reconecte ya, sin esperar a su `ping-restart`.
3. **El servidor deja de responder con la red local intacta:** se deja en manos del `ping-restart` del servidor. Queda fuera del objetivo de 5 s.

Se ignoran las interfaces que no son la salida a la red: `lo`, `utun*` (incluida la propia VPN), `ipsec*`, `bridge*` y `vmenet*` (máquinas virtuales y Colima); también las direcciones de enlace local (169.254.x). Solo cuenta IPv4: las direcciones IPv6 temporales rotan solas y provocarían reconexiones que cortarían las sesiones SSH. Una red solo IPv6 no se vigila.

## Alternativas descartadas
- **`SCDynamicStore` o `NWPathMonitor`:** avisos del sistema en vez de un sondeo, pero añaden una dependencia o código nativo. Un `getifaddrs` por segundo cuesta microsegundos.
- **Ping propio a través del túnel:** la IP de la pasarela del túnel no llega por la interfaz de gestión y depende del servidor.

## Consecuencias
- El criterio de 5 s se cumple para los casos 1 y 2, que son los habituales en un portátil. El caso 3 tarda lo que marque el servidor.
- Tras una suspensión, el cambio de red provoca una reconexión inmediata (adelanta parte de R8).
- Reactivación con la misma red (R8): el mismo hilo compara `SystemTime` con `Instant`, que en macOS no avanza dormido. Un hueco ≥ 10 s se trata como reactivación y envía `signal SIGUSR1`. Las sesiones SSH muertas las cierra `ServerAlive` (15 s × 3).
- El sondeo corre siempre que haya una sesión de VPN; sin VPN no hace nada.
- Observado con el perfil real: OpenVPN 2.6.17 conectado ignoró un SIGTERM externo (`sudo pkill openvpn`) sin registrarlo, pero sí atiende `signal SIGTERM` por la interfaz de gestión, que es lo que usan Desconectar y la salida de la app. Hangar refleja el proceso real: mientras OpenVPN siga vivo, la VPN se muestra activa. Con `kill -9`, el cambio a desconectado es inmediato.

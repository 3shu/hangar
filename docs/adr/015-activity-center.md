# ADR-015: Activity Center, redacción y retención

**Estado:** Aceptado (Fase 7, 2026-12-14).

## Contexto
La Fase 7 pide un Activity Center «con redacción y retención» (spec 13). La spec define la tabla `activity_logs` (módulo, acción, estado, fecha y entidad relacionada) con una retención configurable de, por ejemplo, 90 días (spec 9), y pide una capa de redacción en los logs de `tracing` (spec 4). También exige pruebas con un secreto canario (spec 8.10 y 14). Hoy la protección es solo estructural: ningún secreto se pasa a `tracing`. `logging.rs` deja pendiente la capa de redacción con una marca `ponytail:`.

Hay tres sitios por donde un secreto podría colarse sin que el código lo pase a propósito:
- los mensajes de error de `git`, que pueden citar una URL `https://usuario:token@…`;
- el stderr de `rsync` o de `ssh`, que acaba en `transfers.error`;
- cualquier texto de un proceso externo que se registre en el futuro.

## Decisión
1. **Redacción en `core/redact.rs`:** `redact(&str) -> Cow<str>`, con `regex` (=1.13.2, ya está en el `Cargo.lock` como dependencia transitiva). Sustituye por `***`:
   - la parte de usuario y contraseña de una URL (`esquema://usuario:clave@` pasa a `esquema://***@`);
   - el valor que sigue a `password`, `passwd`, `pwd`, `token`, `secret`, `api_key` o `apikey` con `=` o `:` (sin distinguir mayúsculas);
   - `Authorization: Bearer|Basic …`;
   - los bloques PEM (`-----BEGIN … PRIVATE KEY-----` … `-----END …-----`).

   No intenta detectar secretos arbitrarios, porque eso es imposible. Es una defensa en profundidad: la regla de no pasar secretos a los logs sigue vigente.
2. **Logs redactados:** el writer del archivo de log, y también el de stderr, se envuelve en un `MakeWriter` que pasa cada línea por `redact`. `fmt` escribe cada evento ya formateado con una sola llamada, así que no se corta ningún patrón a la mitad. El stderr pierde los colores ANSI, porque separarían `campo` de `=valor`.
3. **Tabla `activity_logs`** (migración 8):
   `id, at INTEGER (unixepoch), module TEXT CHECK IN ('vpn','ssh','tunnel','transfer','git','server'), action TEXT, status TEXT CHECK IN ('ok','error','info'), entity TEXT NULL, detail TEXT NULL`, con un índice por `at`.
   `entity` es el nombre visible del servidor, perfil, túnel o repositorio en ese momento, y se conserva aunque el objeto se borre después. `detail` es un `Msg` en JSON, para que la interfaz lo traduzca (ADR-012). Antes de guardarlo pasa por `Msg::redacted`, que redacta el texto libre y lo corta a 500 caracteres.
4. **Registro en `features/activity/`:** `record(&Db, Entry)`. Un fallo al escribir solo deja un `warn` y nunca rompe la acción original. Se registran los eventos que importan al usuario, no cada línea de log:

   | Módulo | Acciones |
   |--------|----------|
   | vpn | `connected`, `disconnected`, `failed`, `reconnecting`, `imported`, `deleted` |
   | ssh | `session_opened`, `connectivity` (con su resultado) |
   | tunnel | `up`, `down`, `failed` |
   | transfer | `completed`, `failed`, `canceled` (con el error redactado) |
   | git | `fetch`, `pull`, `push` (`ok` o `error` con el mensaje redactado) |
   | server | `created`, `deleted`, `key_registered`, `key_deleted` |

   El backend envía códigos (`module` y `action`) y la interfaz los traduce (ADR-012). `transfers.error` también se guarda redactado, y `Msg::raw` redacta siempre, así que los errores de git, ssh y rsync tampoco llegan a la interfaz con secretos.
5. **Retención:** la clave `activity.retention_days` en `settings`, entre 1 y 3650, con 90 por defecto. La limpieza (`DELETE … WHERE at < ?`) corre al arrancar, cada 24 h en un hilo y al cambiar el valor.
6. **Comandos:** `activity_list(module?, limit)` devuelve los más recientes primero, con un máximo de 500. `activity_clear()`, `activity_retention()` y `activity_set_retention(days)` validan sus argumentos.
7. **Interfaz:** un panel «Actividad» en la barra lateral de la ventana principal (que no tiene pestañas), con una lista (fecha, módulo, acción, entidad, estado y detalle), un filtro por módulo, un botón de refrescar, uno de vaciar y el campo de retención. Se recarga al montarse y cada vez que la ventana recupera el foco.
8. **Prueba canaria:** una prueba de Rust que hace pasar un canario por las rutas de redacción (una URL con token en un error de git, `password=` en el stderr de rsync y un evento de `tracing` con el canario) y luego busca el canario en la base de datos y en el archivo de log, sin encontrarlo.

## Alternativas descartadas
- **Registro en memoria de los secretos conocidos** (por ejemplo, la contraseña de la VPN mientras se usa), para redactar coincidencias exactas: es más fuerte, pero obliga a mantener los secretos en un global. Se reconsidera si aparece una ruta que registre texto de OpenVPN.
- **Leer el Activity Center desde los archivos de log:** los logs rotan a los 14 días, no tienen estructura y mezclan diagnóstico con actividad.
- **Emitir un evento en vivo hacia la interfaz:** no es necesario para un historial. La pestaña se recarga al mostrarse y tiene un botón de refrescar.
- **Un crate de redacción de terceros:** los patrones son unos pocos y conocidos.

## Criterios de aceptación
- Conectar o desconectar la VPN, abrir un SSH, levantar un túnel, terminar una transferencia y hacer un fetch, pull o push dejan cada uno una entrada en «Actividad», con su entidad y su estado.
- Un push fallido contra `https://u:CANARIO@…` muestra el error con `***` en vez del canario, y `grep -r CANARIO` sobre el directorio de datos y el de logs no encuentra nada.
- Con la retención en 1 día, las entradas más antiguas desaparecen al guardar el valor. El valor se conserva tras reiniciar.
- Las pruebas de `redact` cubren cada patrón y los casos que no se deben tocar (rutas, `password` sin valor, texto normal).

## Consecuencias
- Hay una migración nueva y la dependencia directa `regex` (ya estaba compilada como transitiva). Se toca el logging, que es parte de la seguridad: requiere revisión humana.
- `logging.rs` pierde su marca `ponytail:` de «sin redacción».
- ponytail: sin exportar la actividad ni buscar texto libre; se añaden si el uso diario lo pide.

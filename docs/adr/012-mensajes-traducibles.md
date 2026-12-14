# ADR-012: Mensajes del backend traducibles

**Estado:** Aceptado (Fase 6, 2026-12-14).

## Contexto
La interfaz sigue el idioma del sistema (ADR-009), pero el backend redacta en español los errores de los comandos (`AppError`) y los textos de algunos eventos: el detalle de la VPN, el fallo de un túnel y el de una transferencia, que además se guarda en SQLite. Con el sistema en inglés, la interfaz mezcla idiomas.

## Decisión
1. Rust no redacta texto para el usuario. Envía un **`Msg`**: un enum serializable con un `code` y sus datos (`{ code: "duplicateRepo" }`, `{ code: "nameLength" }`, `{ code: "overwrites", path }`). specta lo exporta como unión discriminada.
2. `AppError` lleva un `Msg` (`Internal`, `InvalidArgument`) o una lista de `Msg` (`NeedsConfirmation`, que puede tener varios motivos).
3. Lo que sale de otras herramientas (git, ssh, rsync, openvpn, el sistema) se envía tal cual en **`Msg::Raw { text }`**: no se traduce lo que no escribimos. Los fallos inesperados (SQLite, E/S) van en **`Msg::Internal { text }`**.
4. El frontend traduce con `t.msg[code](datos)`. El tipo de `t.msg` se deriva de la unión generada, así que un código nuevo sin traducir en `en.ts` y `es.ts` rompe `tsc`. Un único `errorText(e)` sustituye a los `message(e)` de cada panel.
5. El detalle de la VPN (`VpnStatus.detail`) y el fallo de un túnel o de una transferencia pasan a ser `Msg`. La columna `transfers.error` guarda el `Msg` en JSON; si una fila antigua no lo es, se lee como `Raw`.
6. Los `#[error(...)]` de los `thiserror` quedan solo para los logs, sin cambios.

## Alternativas descartadas
- **Traducir en Rust con el idioma de `system_ui_language`:** duplica los diccionarios y rompe la regla del ADR-009 de que todo texto visible pase por `t`.
- **Un `code: string` libre junto al mensaje:** sin la unión generada, `tsc` no detecta los códigos sin traducir.

## Consecuencias
- Cada mensaje nuevo para el usuario es una variante de `Msg` y dos entradas en `en.ts` y `es.ts`.
- Los textos de herramientas externas salen en el idioma de esas herramientas (casi siempre inglés).
- El historial de transferencias anterior a este cambio muestra su texto original.

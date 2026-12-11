# ADR-002: Transporte de bytes del PTY al frontend

**Estado:** Aceptado (Fase 1, 2026-12-11). Los umbrales numéricos son provisionales hasta la prueba de 50 MB de la puerta de la Fase 1.

## Contexto
La salida del PTY son bytes arbitrarios: pueden partir una secuencia UTF-8 o de escape entre dos lecturas. La spec (6.2) pide enviar bytes, no texto, agrupar la salida y aplicar control de flujo. Las opciones eran un `Channel` con carga binaria o base64 sobre JSON. Los eventos de Tauri se reservan para estado.

Verificado en el código de `tauri 2.13.0` (`src/ipc/channel.rs`) y `@tauri-apps/api` (`core.js`):

- `Channel<InvokeResponseBody>` con `InvokeResponseBody::Raw(Vec<u8>)` llega a JavaScript como `ArrayBuffer`. En cambio, `Channel<Vec<u8>>` se serializa como un array JSON de números: no usarlo.
- Las cargas de menos de 1024 bytes se entregan por `eval` como `new Uint8Array([...])`. Las de 1024 bytes o más se encolan en Rust y el webview las recoge con una llamada IPC (`plugin:__TAURI_CHANNEL__|fetch`) que devuelve los bytes sin JSON ni base64.
- Cada mensaje lleva un índice y el `Channel` de JS reordena antes de entregar, así que el orden está garantizado.
- `send` no bloquea: la cola de Rust crece sin límite si el webview no consume. **El Channel no aporta backpressure.**
- La CSP actual ya permite `connect-src ipc: http://ipc.localhost`.

## Decisión
**Channel binario** (`InvokeResponseBody::Raw`), uno por sesión, creado por el frontend y pasado al comando que abre o adjunta la sesión.

- **Agrupación:** el hilo lector acumula hasta 16 ms o 64 KiB, lo que ocurra antes. Si no llega más salida, envía en cuanto termina la ventana, para que el eco del teclado no tarde más de 16 ms.
- **Control de flujo:** Rust cuenta los bytes enviados y no confirmados. El frontend confirma con un comando `terminal_ack(session, bytes)` desde el callback de `term.write(data, cb)` de xterm.js, agrupando las confirmaciones (no una por mensaje). Por encima de **512 KiB** sin confirmar, el hilo lector deja de leer del PTY; el kernel bloquea entonces al proceso cuando se llena el buffer del PTY. La lectura se reanuda por debajo de **128 KiB**. Así ninguna cola crece sin límite.
- **UTF-8:** se pasan bytes tal cual; `term.write(Uint8Array)` de xterm.js conserva el estado del decodificador entre llamadas.

## Alternativas descartadas
- **base64 sobre JSON:** +33 % de tamaño y codificar/decodificar en ambos extremos; sin ventaja frente a `Raw`.
- **Eventos de Tauri:** sin orden garantizado por sesión ni carga binaria; la spec los reserva para estado.
- **WebSocket o protocolo propio:** un servidor o protocolo más que asegurar y añadir a la CSP, para algo que `Channel` ya resuelve.

## Consecuencias
- Cada bloque de 1 KiB o más cuesta un `eval` más una llamada IPC. Con la agrupación son como mucho unos 60 mensajes por segundo y sesión en ráfagas.
- El control de flujo es responsabilidad nuestra; la prueba de 50 MB debe confirmar que la UI responde en menos de 100 ms y que la memoria no crece.
- Si `tauri` cambia el mecanismo de entrega (el código anuncia `plugin:channel|fetch` para la v3), revisar este ADR al actualizar.

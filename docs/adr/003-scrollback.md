# ADR-003: Scrollback de las sesiones de terminal

**Estado:** Aceptado (Fase 1, 2026-12-11). Los tamaños son provisionales hasta medir memoria con tres sesiones.

## Contexto
Cambiar de pestaña no cierra la sesión, y ocultar la ventana tampoco (spec 6.3). Hay que decidir dónde vive el historial de salida y cómo se recupera si el webview se recrea (recarga en desarrollo, ventana cerrada y reabierta). La salida puede contener datos sensibles.

## Decisión
**xterm.js montado + ring buffer acotado en Rust**, como propone la spec.

- **Frontend:** cada sesión tiene su instancia de xterm.js, que sigue montada mientras exista la sesión (las pestañas inactivas se ocultan, no se desmontan). `scrollback` de 10 000 líneas. Es la fuente del historial visible.
- **Rust:** cada sesión guarda los últimos **2 MiB** de salida en un ring buffer (`VecDeque<u8>`). Solo sirve para reconstruir la vista cuando aparece un xterm nuevo para una sesión existente.
- **Adjuntar sin carreras:** el comando que conecta un Channel a una sesión toma, bajo el mismo lock, una copia del buffer y registra el Channel. Envía primero la copia y después la salida nueva, así que ni se pierden bytes ni se duplican.
- **Corte del buffer:** al descartar el principio se puede partir una secuencia UTF-8 o de escape. Al reconstruir, xterm.js empieza con `reset()` y se descartan los bytes anteriores al primer `\n` del buffer. En el peor caso se pierde parte de una línea.
- **Privacidad:** el buffer vive solo en memoria. No se escribe a disco ni se registra en logs ni en el Activity Center, y se libera al cerrar la sesión. `terminal.clear_buffer` lo vacía.

## Alternativas descartadas
- **Solo xterm.js:** si el webview se recrea, se pierde todo lo visible de las sesiones vivas.
- **Solo Rust (desmontar xterm al cambiar de pestaña):** reescribir hasta 2 MiB en cada cambio de pestaña; lento y con parpadeo.
- **Persistir el scrollback a disco:** guarda en claro la salida de sesiones remotas; contradice la sección 8.

## Consecuencias
- Memoria acotada: unos 2 MiB por sesión en Rust más el scrollback de xterm.js.
- Tras reconstruir, el historial puede ser más corto que el que había en xterm.js (2 MiB frente a 10 000 líneas).
- Un estado de terminal persistente (modo de pantalla alternativa, por ejemplo de `vim`) se restaura solo si su secuencia de activación sigue dentro de los 2 MiB; si no, se ve el texto sin ese modo hasta que el programa redibuje (Ctrl-L).

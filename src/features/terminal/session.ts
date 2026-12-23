// Una sesión PTY en el frontend: su instancia de xterm.js, el Channel de salida y el
// control de flujo (ADR-002). Vive fuera de React: la pestaña solo monta su elemento.
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { Channel } from "@tauri-apps/api/core";
import { commands } from "../../bindings";
import { chunks } from "./chunks.ts";

/** Confirmaciones agrupadas: muy por debajo de LOW_WATER (128 KiB) en Rust. */
const ACK_EVERY = 32 * 1024;
const RESIZE_DEBOUNCE_MS = 100;

// Mensajes < 1 KiB llegan como Uint8Array; los mayores, como ArrayBuffer (ADR-002).
function toBytes(msg: ArrayBuffer | Uint8Array): Uint8Array {
  return msg instanceof Uint8Array ? msg : new Uint8Array(msg);
}

export class TermSession {
  readonly term: Terminal;
  readonly element: HTMLDivElement;
  id = -1;
  exited = false;
  private fit = new FitAddon();
  private pendingAck = 0;
  // Las escrituras se encadenan: dos invoke en vuelo no garantizan orden.
  private writes: Promise<unknown> = Promise.resolve();
  private observer: ResizeObserver;
  private resizeTimer: number | undefined;

  private constructor() {
    this.element = document.createElement("div");
    this.element.className = "term-host";
    this.term = new Terminal({
      fontFamily: "Menlo, Monaco, monospace",
      fontSize: 13,
      theme: { background: "#111214" }, // `--term` en styles.css
      scrollback: 10_000, // ADR-003
      cursorBlink: true,
      // ponytail: sin addons de enlaces ni de portapapeles: OSC 52 y la apertura de
      // enlaces quedan desactivados (spec 6.4). Añadirlos con confirmación.
    });
    this.term.loadAddon(this.fit);
    this.term.open(this.element);
    this.term.onData((d) => this.send(d));
    // ponytail: onBinary (modo de ratón X10) no se envía: terminal_write recibe String
    // y lo recodificaría en UTF-8. Añadir un comando con bytes si algún programa lo usa.
    this.term.onResize(({ cols, rows }) => {
      if (this.id >= 0 && !this.exited) commands.terminalResize(this.id, cols, rows).catch(warn);
    });
    this.observer = new ResizeObserver(() => {
      window.clearTimeout(this.resizeTimer);
      this.resizeTimer = window.setTimeout(() => this.refit(), RESIZE_DEBOUNCE_MS);
    });
    this.observer.observe(this.element);
  }

  /** Abre una shell nueva. `host` debe estar en el DOM para medir el tamaño. */
  static open(host: HTMLElement): Promise<TermSession> {
    return TermSession.start(host, commands.terminalOpen);
  }

  /** Abre `ssh` al servidor `serverId` (host key nueva: se acepta en la propia pestaña). */
  static openSsh(host: HTMLElement, serverId: number): Promise<TermSession> {
    return TermSession.start(host, (cols, rows, ch) => commands.terminalOpenSsh(serverId, cols, rows, ch));
  }

  /** Shell local en la carpeta del repositorio `repoId`. */
  static openRepo(host: HTMLElement, repoId: number): Promise<TermSession> {
    return TermSession.start(host, (cols, rows, ch) => commands.repoOpenTerminal(repoId, cols, rows, ch));
  }

  private static async start(
    host: HTMLElement,
    opener: (cols: number, rows: number, ch: Channel<ArrayBuffer>) => Promise<number>,
  ): Promise<TermSession> {
    const s = new TermSession();
    host.appendChild(s.element);
    s.refit();
    try {
      s.id = await opener(s.term.cols, s.term.rows, s.channel());
    } catch (e) {
      s.dispose();
      throw e;
    }
    return s;
  }

  /** Se reconecta a una sesión viva tras recrear el webview (ADR-003). */
  static async attach(host: HTMLElement, id: number): Promise<TermSession> {
    const s = new TermSession();
    host.appendChild(s.element);
    s.id = id;
    try {
      await commands.terminalAttach(id, s.channel());
    } catch (e) {
      s.dispose();
      throw e;
    }
    s.refit();
    commands.terminalResize(id, s.term.cols, s.term.rows).catch(warn);
    return s;
  }

  private channel(): Channel<ArrayBuffer> {
    const ch = new Channel<ArrayBuffer>();
    ch.onmessage = (msg) => {
      const bytes = toBytes(msg);
      this.term.write(bytes, () => this.ack(bytes.length));
    };
    return ch;
  }

  private ack(n: number) {
    this.pendingAck += n;
    if (this.pendingAck < ACK_EVERY || this.id < 0) return;
    const bytes = this.pendingAck;
    this.pendingAck = 0;
    commands.terminalAck(this.id, bytes).catch(warn);
  }

  private send(data: string) {
    if (this.id < 0 || this.exited) return;
    for (const part of chunks(data)) {
      this.writes = this.writes.then(() => commands.terminalWrite(this.id, part)).catch(warn);
    }
  }

  /** Ajusta filas y columnas al contenedor; no hace nada si la pestaña está oculta. */
  refit() {
    if (this.element.clientWidth > 0 && this.element.clientHeight > 0) this.fit.fit();
  }

  focus() {
    this.term.focus();
  }

  markExited() {
    this.exited = true;
  }

  /** Libera la vista. No cierra la sesión en Rust: eso es `terminalClose`. */
  dispose() {
    window.clearTimeout(this.resizeTimer);
    this.observer.disconnect();
    this.term.dispose();
    this.element.remove();
  }
}

function warn(e: unknown) {
  console.warn("terminal:", e);
}

import { useEffect, useRef, useState } from "react";
import "@xterm/xterm/css/xterm.css";
import { events } from "../../bindings";
import { errorText, t } from "../../i18n";
import { TermSession } from "./session";

// StrictMode monta dos veces en desarrollo: una sola sesión por ventana.
let opening: Promise<TermSession> | null = null;

/** Ventana con una sola sesión ssh (ADR-013). Rust la cierra al destruirse la ventana. */
export function TermWindow({ serverId }: { serverId: number }) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!hostRef.current) return;
    // ponytail: sin reconexión tras recargar el webview; la ventana principal sí la tiene.
    opening ??= TermSession.openSsh(hostRef.current, serverId);
    opening.then((s) => s.focus(), (e) => setError(errorText(e)));
    const off = events.terminalExited.listen(async ({ payload }) => {
      const s = await opening;
      if (s?.id === payload.id && !s.exited) {
        s.markExited();
        s.term.write(`\r\n${t.terminalExited}\r\n`);
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, [serverId]);

  return (
    <main className="workspace">
      {error && (
        <p role="alert" className="error">
          {t.error(error)}
        </p>
      )}
      <div className="term-area" ref={hostRef} />
    </main>
  );
}

import type { Server_Serialize } from "../../bindings";
import { t } from "../../i18n";

/** El área de la terminal cuando el servidor no tiene ninguna abierta. */
export function ServerSummary({ server, onOpenTerminal }: { server: Server_Serialize; onOpenTerminal: () => void }) {
  return (
    <div className="empty-area">
      <p>{t.serverNoTerminal(server.name)}</p>
      <button type="button" className="btn" onClick={onOpenTerminal}>
        {t.serverOpenTerminal}
      </button>
    </div>
  );
}

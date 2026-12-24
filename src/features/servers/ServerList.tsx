import type { Server_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { IconButton } from "../shell/icons";
import { EnvBadge } from "./EnvBadge";
import { describeTarget } from "./form";

interface Props {
  servers: Server_Serialize[];
  selectedId: number | null;
  error: string | null;
  onSelect: (id: number) => void;
  onOpenTerminal: (s: Server_Serialize) => void;
  onAdd: () => void;
  onImport: () => void;
}

export function ServerList({ servers, selectedId, error, onSelect, onOpenTerminal, onAdd, onImport }: Props) {
  return (
    <section className="server-list" aria-labelledby="servers-title">
      <header>
        <h2 id="servers-title">{t.servers}</h2>
        <IconButton name="import" label={t.serverImport} onClick={onImport} />
        <IconButton name="plus" label={t.serverAdd} onClick={onAdd} />
      </header>
      {error && (
        <p role="alert" className="error">
          {t.error(error)}
        </p>
      )}
      <ul>
        {servers.length === 0 && !error && <li className="hint">{t.serverNone}</li>}
        {servers.map((s) => (
          <li key={s.id} className={s.id === selectedId ? "server-row selected" : "server-row"}>
            <button
              type="button"
              className="server-pick"
              aria-current={s.id === selectedId || undefined}
              onClick={() => onSelect(s.id)}
              title={`${s.name} · ${describeTarget(s.target)}`}
            >
              <span className="ellipsis">
                {s.favorite && "★ "}
                {s.name}
              </span>
              <EnvBadge env={s.environment} />
            </button>
            <IconButton name="terminal" label={t.serverOpenTerminalOn(s.name)} onClick={() => onOpenTerminal(s)} />
          </li>
        ))}
      </ul>
    </section>
  );
}

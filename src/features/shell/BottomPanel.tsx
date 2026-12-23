import type { Key, Server_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { ConnectionPane } from "../servers/ConnectionPane";
import { TransferSection } from "../transfers/TransferSection";
import type { TransfersData } from "../transfers/useTransfers";
import { TunnelSection } from "../tunnels/TunnelSection";
import type { TunnelsData } from "../tunnels/useTunnels";
import { IconButton } from "./icons";
import { useMedia } from "./useMedia";

export type PanelTab = "tunnels" | "transfers" | "connection" | "notes";

/** `open: null` = según la altura de la ventana, hasta que el usuario elija. */
export interface PanelState {
  tab: PanelTab;
  open: boolean | null;
}

interface Props {
  server: Server_Serialize;
  keys: Key[];
  tunnels: TunnelsData;
  transfers: TransfersData;
  panel: PanelState;
  setPanel: (p: PanelState) => void;
}

/**
 * Lo del servidor seleccionado, bajo la terminal. Los paneles están siempre montados y el
 * CSS decide si se ve uno (pestañas) o todos (ventana ancha): así un formulario a medias
 * no se pierde. Se monta con `key={server.id}`.
 */
export function BottomPanel({ server, keys, tunnels, transfers, panel, setPanel }: Props) {
  const short = useMedia("(max-height: 600px)");
  const open = panel.open ?? !short;

  const count = tunnels.tunnels.filter((x) => x.serverId === server.id).length;
  const tabs: [PanelTab, string][] = [
    ["tunnels", count ? `${t.tunnels} (${count})` : t.tunnels],
    ["transfers", t.transfers],
    ["connection", t.connection],
    ["notes", t.serverNotes],
  ];
  const pane = (tab: PanelTab) => ({ className: panel.tab === tab ? "pane active" : "pane" });

  return (
    <section className={open ? "panel open" : "panel"} aria-label={t.serverPanel(server.name)}>
      <div className="panel-bar">
        <div role="tablist" className="panel-tabs" aria-label={t.serverPanel(server.name)}>
          {tabs.map(([tab, label]) => (
            <button
              key={tab}
              type="button"
              role="tab"
              aria-selected={open && panel.tab === tab}
              onClick={() => setPanel({ tab, open: true })}
            >
              {label}
            </button>
          ))}
        </div>
        <IconButton
          name={open ? "down" : "up"}
          label={open ? t.panelCollapse : t.panelExpand}
          onClick={() => setPanel({ ...panel, open: !open })}
        />
      </div>
      {/* Oculto, no desmontado, al plegar. */}
      <div className="panes" hidden={!open}>
        <div {...pane("tunnels")}>
          <TunnelSection serverId={server.id} data={tunnels} />
        </div>
        <div {...pane("transfers")}>
          <TransferSection serverId={server.id} data={transfers} />
        </div>
        <div className="pane-group">
          <div {...pane("connection")}>
            <ConnectionPane server={server} keys={keys} />
          </div>
          <div {...pane("notes")}>
            <div className="pane-head">
              <h2>{t.serverNotes}</h2>
            </div>
            <p className="notes">{server.notes || t.serverNoNotes}</p>
          </div>
        </div>
      </div>
    </section>
  );
}

import type { VpnStatus_Serialize } from "../../bindings";
import { describeMsg, t } from "../../i18n";
import { profileLabel } from "../vpn/policy";
import { Status, type Tone } from "./icons";
import type { RunningItem } from "./running";

const VPN_TONE: Record<VpnStatus_Serialize["state"], Tone> = {
  connected: "on",
  connecting: "busy",
  reconnecting: "busy",
  disconnected: "off",
  error: "error",
};

function itemText(x: RunningItem): string {
  if (x.kind === "tunnel") {
    const text = t.runningTunnel(x.server, x.port ?? 0);
    if (x.tone === "on") return text;
    const state = x.tone === "error" ? t.tunnelState.failed : x.attempt ? t.runningRetrying : t.tunnelState.starting;
    return `${state}: ${text}`;
  }
  return (x.direction === "upload" ? t.runningUpload : t.runningDownload)(x.server, x.percent ?? 0);
}

interface Props {
  vpn: VpnStatus_Serialize;
  /** Fallo al conectar que no llegó como estado. */
  failure: string | null;
  items: RunningItem[];
  onItem: (x: RunningItem) => void;
  /** Conectar o desconectar, según el estado. */
  onVpn: () => void;
}

/** VPN, túneles y transferencias de todos los servidores (ADR-020). */
export function RunningNow({ vpn, failure, items, onItem, onVpn }: Props) {
  const idle = vpn.state === "disconnected" || vpn.state === "error";
  const tunnels = items.filter((x) => x.kind === "tunnel").length;
  const failed = items.some((x) => x.tone === "error");
  const label = vpn.profile && !idle ? profileLabel(vpn.profile) : t.vpnState[vpn.state];
  return (
    <section className="running" aria-labelledby="running-title">
      <h2 id="running-title">{t.running}</h2>
      <div className="running-vpn">
        <Status tone={VPN_TONE[vpn.state]} />
        <span className="ellipsis" title={`${t.vpnState[vpn.state]} · ${label}`}>
          {label}
        </span>
        <button type="button" className="btn small" onClick={onVpn}>
          {idle ? t.vpnConnect : t.vpnDisconnect}
        </button>
      </div>
      {/* Conectada basta con el nombre; cualquier otro estado se escribe. */}
      {!idle && vpn.state !== "connected" && (
        <p role="status" className="vpn-detail hint">
          {[t.vpnState[vpn.state], vpn.detail && describeMsg(vpn.detail)].filter(Boolean).join(" · ")}
        </p>
      )}
      {idle && (failure || (vpn.state === "error" && vpn.detail)) && (
        <p role="alert" className="error">
          {failure ?? describeMsg(vpn.detail!)}
        </p>
      )}
      {/* La lista o los totales: lo decide el CSS según la altura. */}
      <ul>
        {items.length === 0 && <li className="hint">{t.runningNone}</li>}
        {items.map((x) => (
          <li key={x.key}>
            <button
              type="button"
              className={x.tone === "error" ? "error-text" : undefined}
              title={x.attempt ? `${itemText(x)} · ${t.runningAttempt(x.attempt)}` : itemText(x)}
              onClick={() => onItem(x)}
            >
              <Status tone={x.tone} />
              <span className="ellipsis">{itemText(x)}</span>
            </button>
          </li>
        ))}
      </ul>
      <p className={failed ? "totals error-text" : "totals"}>
        {failed && <Status tone="error" />}
        {items.length ? t.runningTotals(tunnels, items.length - tunnels) : t.runningNone}
      </p>
    </section>
  );
}

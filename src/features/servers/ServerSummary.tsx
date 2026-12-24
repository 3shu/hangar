import type { ReactNode } from "react";
import type { Server_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { profileLabel, type VpnPolicy } from "../vpn/policy";

interface Props {
  server: Server_Serialize;
  policy: VpnPolicy;
  onOpenTerminal: () => void;
  /** Formulario de VPN, si el servidor requiere otra que la activa. */
  children: ReactNode;
}

/** El área de la terminal cuando el servidor no tiene ninguna abierta. */
export function ServerSummary({ server, policy, onOpenTerminal, children }: Props) {
  // También mientras conecta: si se desmontara, un código rechazado borraría el formulario.
  if (policy.kind === "switch" || policy.kind === "pending") {
    const active = policy.kind === "switch" ? policy.active : null;
    return (
      <div className="empty-area">
        <div className="card">
          <h2>{active ? t.vpnSwitchTitle(profileLabel(policy.required)) : t.vpnConnectTitle}</h2>
          <p className="hint">
            {policy.kind === "pending"
              ? t.serverVpnPending
              : t.serverVpnNeeded(profileLabel(policy.required), active && profileLabel(active))}
          </p>
          {children}
        </div>
      </div>
    );
  }
  return (
    <div className="empty-area">
      <p>{t.serverNoTerminal(server.name)}</p>
      <button type="button" className="btn" onClick={onOpenTerminal}>
        {t.serverOpenTerminal}
      </button>
    </div>
  );
}

import { useEffect, useRef } from "react";
import type { Server_Serialize } from "../../bindings";
import { t } from "../../i18n";
import { Icon, Status } from "../shell/icons";
import { profileLabel, type VpnPolicy } from "../vpn/policy";
import { EnvBadge } from "./EnvBadge";
import { describeTarget } from "./form";

interface Props {
  server: Server_Serialize;
  policy: VpnPolicy;
  checking: boolean;
  onCheck: () => void;
  onEdit: () => void;
  onOpenTerminal: () => void;
  /** Conectar o cambiar a la VPN requerida; sin él, el formulario ya está a la vista. */
  onVpn?: () => void;
}

/** Cabecera del servidor seleccionado: qué es, su VPN y las acciones. */
export function ServerHeader({ server, policy, checking, onCheck, onEdit, onOpenTerminal, onVpn }: Props) {
  const more = useRef<HTMLDetailsElement>(null);

  // `<details>` no se cierra al pulsar fuera.
  useEffect(() => {
    const close = (e: PointerEvent) => {
      if (more.current && !more.current.contains(e.target as Node)) more.current.open = false;
    };
    window.addEventListener("pointerdown", close);
    return () => window.removeEventListener("pointerdown", close);
  }, []);

  const fromMenu = (action: () => void) => () => {
    if (more.current) more.current.open = false;
    action();
  };
  const checkLabel = checking ? t.serverChecking : t.serverCheckShort;

  return (
    <header className="server-header">
      <div className="ident">
        <h1>
          <span className="ellipsis" title={server.name}>
            {server.name}
          </span>
          <EnvBadge env={server.environment} />
        </h1>
        <p className="mono ellipsis">{describeTarget(server.target)}</p>
      </div>
      <VpnState policy={policy} onVpn={onVpn} />
      <span className="spacer" />
      <button type="button" className="btn roomy" disabled={checking} title={t.serverCheck} onClick={onCheck}>
        {checkLabel}
      </button>
      <button type="button" className="btn roomy" onClick={onEdit}>
        {t.edit}
      </button>
      <details
        ref={more}
        className="more"
        onKeyDown={(e) => {
          if (e.key === "Escape") e.currentTarget.open = false;
        }}
      >
        <summary className="icon-btn" aria-label={t.moreActions} title={t.moreActions}>
          <Icon name="more" />
        </summary>
        <div className="menu">
          <button type="button" disabled={checking} onClick={fromMenu(onCheck)}>
            {checkLabel}
          </button>
          <button type="button" onClick={fromMenu(onEdit)}>
            {t.edit}
          </button>
        </div>
      </details>
      <button type="button" className="btn primary" onClick={onOpenTerminal}>
        {t.serverOpenTerminal}
      </button>
    </header>
  );
}

function VpnState({ policy, onVpn }: { policy: VpnPolicy; onVpn?: () => void }) {
  if (policy.kind === "none") return null;
  const ok = policy.kind === "ok" || policy.kind === "pending";
  return (
    <div className={policy.kind === "ok" ? "vpn-need roomy" : "vpn-need"}>
      <span className="label">{t.serverVpn}</span>
      {policy.kind === "switch" && onVpn ? (
        <button type="button" className="link error-text" onClick={onVpn}>
          <Status tone="error" />
          {t.vpnNotConnected(profileLabel(policy.required))}
        </button>
      ) : (
        <span className={ok ? "state" : "state error-text"}>
          <Status tone={policy.kind === "ok" ? "on" : policy.kind === "pending" ? "busy" : "error"} />
          {policy.kind === "ok"
            ? t.vpnIsConnected(profileLabel(policy.required))
            : policy.kind === "pending"
              ? t.serverVpnPending
              : policy.kind === "switch"
                ? t.vpnNotConnected(profileLabel(policy.required))
                : t.serverVpnMissing(profileLabel(policy.required))}
        </span>
      )}
    </div>
  );
}

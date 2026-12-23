import { useState } from "react";
import { requestSsh } from "../terminal/openSsh";
import {
  commands,
  events,
  type EffectiveConfig_Serialize,
  type ReachResult_Serialize,
  type Server_Serialize,
} from "../../bindings";
import { errorText, t } from "../../i18n";
import { EnvBadge } from "./EnvBadge";
import { ImportDialog } from "./ImportDialog";
import { KeyPanel } from "./KeyPanel";
import { ServerDialog } from "./ServerDialog";
import { TransferSection } from "../transfers/TransferSection";
import { TunnelSection } from "../tunnels/TunnelSection";
import type { TransfersData } from "../transfers/useTransfers";
import type { TunnelsData } from "../tunnels/useTunnels";
import type { VpnData } from "../vpn/useVpn";
import type { ServersData } from "./useServers";
import { profileLabel, vpnPolicy } from "../vpn/policy";

/** Espera a que la VPN quede apagada tras pedir la desconexión (máx. 15 s). */
function disconnectAndWait(): Promise<void> {
  return new Promise((resolve, reject) => {
    const off = events.vpnStatus.listen(({ payload }) => {
      if (payload.state === "disconnected" || payload.state === "error") done(resolve);
    });
    const timer = setTimeout(() => done(() => reject(new Error("timeout"))), 15000);
    const done = (f: () => void) => {
      clearTimeout(timer);
      off.then((u) => u());
      f();
    };
    // Tras registrar el listener: así no se pierde el evento.
    off.then(() => commands.vpnDisconnect());
  });
}


function describe(s: Server_Serialize): string {
  const tg = s.target;
  if (tg.kind === "alias") return tg.alias;
  return `${tg.user ? `${tg.user}@` : ""}${tg.host}${tg.port ? `:${tg.port}` : ""}`;
}

interface Props {
  data: ServersData;
  vpnData: VpnData;
  tunnels: TunnelsData;
  transfers: TransfersData;
}

export function ServerPanel({ data, vpnData, tunnels, transfers }: Props) {
  const { servers, keys, refresh } = data;
  const { status: vpn, profiles: vpnProfiles } = vpnData;
  // Atado al id: una comprobación lenta de A no debe mostrarse bajo B.
  const [reachOf, setReachOf] = useState<{ id: number; r: ReachResult_Serialize | "checking" } | null>(null);
  const [switching, setSwitching] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  // `id: null` = alta nueva.
  const [dialog, setDialog] = useState<{ id: number | null } | "import" | null>(null);
  const [effective, setEffective] = useState<EffectiveConfig_Serialize | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const open = (id: number) => {
    setSelected(id);
    setEffective(null);
    setNotice(null);
  };

  const edit = (id: number | null) => {
    // Perfiles importados desde la barra de VPN después de abrir la ventana.
    vpnData.refresh();
    setDialog({ id });
  };

  const showEffective = async () => {
    if (selected === null) return;
    try {
      setEffective(await commands.serverEffectiveConfig(selected));
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const check = async () => {
    const id = selected;
    if (id === null) return;
    setReachOf({ id, r: "checking" });
    try {
      const r = await commands.serverCheck(id);
      setReachOf((cur) => (cur?.id === id ? { id, r } : cur));
    } catch (e) {
      setReachOf((cur) => (cur?.id === id ? null : cur));
      setNotice(t.error(errorText(e)));
    }
  };

  // Solo con el clic del usuario (spec 7.3): apaga la activa y conecta la requerida
  // con las credenciales de Keychain.
  const switchVpn = async (required: string, active: string | null) => {
    setSwitching(true);
    setNotice(null);
    try {
      if (active) await disconnectAndWait();
      await commands.vpnConnect(required, null, null, null, false);
    } catch (e) {
      setNotice(t.serverVpnSwitchFailed(errorText(e)));
    }
    setSwitching(false);
  };

  const saved = servers.find((s) => s.id === selected);
  const vpnNotice = () => {
    const p = vpnPolicy(saved?.vpnProfile ?? null, vpn, vpnProfiles);
    switch (p.kind) {
      case "none":
        return null;
      case "ok":
        return <p className="notice">{t.serverVpnOk(profileLabel(saved?.vpnProfile ?? ""))}</p>;
      case "pending":
        return <p className="notice">{t.serverVpnPending}</p>;
      case "missing":
        return <p className="notice warn">{t.serverVpnMissing(profileLabel(p.required))}</p>;
      case "switch":
        return (
          <div className="notice warn">
            {t.serverVpnNeeded(profileLabel(p.required), p.active && profileLabel(p.active))}{" "}
            <button type="button" disabled={switching} onClick={() => switchVpn(p.required, p.active)}>
              {t.serverVpnSwitch(profileLabel(p.required))}
            </button>
          </div>
        );
    }
  };

  const reach = reachOf && reachOf.id === selected ? reachOf.r : null;
  return (
    <aside className="servers">
      <header>
        <span>{t.servers}</span>
        <span>
          <button onClick={() => setDialog("import")} title={t.serverImport} aria-label={t.serverImport}>
            ⤓
          </button>
          <button
            onClick={() => edit(null)}
            title={t.serverAdd}
            aria-label={t.serverAdd}
          >
            +
          </button>
        </span>
      </header>
      <ul>
        {servers.length === 0 && <li className="empty">{t.serverNone}</li>}
        {servers.map((s) => (
          <li key={s.id}>
            <button
              className={selected === s.id ? "selected" : ""}
              onClick={() => open(s.id)}
              title={describe(s)}
            >
              <span className="server-name">
                {s.favorite && "★ "}
                {s.name}
              </span>
              <EnvBadge env={s.environment} />
            </button>
          </li>
        ))}
      </ul>

      {saved && (
        <div className="server-form">
          <div className="row">
            <button type="button" onClick={() => edit(saved.id)}>
              {t.serverEdit(saved.name)}
            </button>
            <button type="button" onClick={showEffective}>
              {t.serverEffective}
            </button>
          </div>
          {saved.notes && <p className="notice">{saved.notes}</p>}
          {vpnNotice()}
          <button type="button" onClick={check} disabled={reach === "checking"}>
            {reach === "checking" ? t.serverChecking : t.serverCheck}
          </button>
          <button type="button" onClick={() => requestSsh({ id: saved.id, name: saved.name, env: saved.environment })}>
            {t.serverOpenTerminal}
          </button>
          {reach && reach !== "checking" && (
            <p className={`reach ${reach.reach}`}>
              {t.reach[reach.reach]} · {reach.elapsedMs} ms
              {reach.reach !== "ok" && reach.detail && <small>{reach.detail}</small>}
              {reach.reach === "hostKeyUnknown" && (
                <button type="button" className="primary" onClick={() => requestSsh({ id: saved.id, name: saved.name, env: saved.environment })}>
                  {t.serverOpenTerminalHostKey}
                </button>
              )}
            </p>
          )}
          {effective && (
            <dl className="effective">
              <dt>{t.serverHost}</dt>
              <dd>{effective.hostname}</dd>
              <dt>{t.serverUser}</dt>
              <dd>{effective.user}</dd>
              <dt>{t.serverPort}</dt>
              <dd>{effective.port}</dd>
              {effective.proxyJump && (
                <>
                  <dt>ProxyJump</dt>
                  <dd>{effective.proxyJump}</dd>
                </>
              )}
              {effective.identityFiles.length > 0 && (
                <>
                  <dt>IdentityFile</dt>
                  {effective.identityFiles.map((p) => (
                    <dd key={p}>{p}</dd>
                  ))}
                </>
              )}
            </dl>
          )}
        </div>
      )}
      {selected !== null && <TunnelSection serverId={selected} data={tunnels} />}
      {selected !== null && <TransferSection serverId={selected} data={transfers} />}
      {(notice ?? data.error) && <p className="notice">{notice ?? t.error(data.error!)}</p>}
      <KeyPanel keys={keys} onChange={refresh} />
      {dialog === "import" && <ImportDialog onDone={refresh} onClose={() => setDialog(null)} />}
      {dialog !== null && dialog !== "import" && (
        <ServerDialog
          server={servers.find((s) => s.id === dialog.id) ?? null}
          keys={keys}
          profiles={vpnProfiles}
          onSaved={async (s) => {
            setDialog(null);
            await refresh();
            open(s.id);
          }}
          onDeleted={async () => {
            setDialog(null);
            setSelected(null);
            await refresh();
          }}
          onKeyAdded={refresh}
          onClose={() => setDialog(null)}
        />
      )}
    </aside>
  );
}

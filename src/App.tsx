import { useCallback, useEffect, useMemo, useState } from "react";
import { commands, tauriEvents, type Server_Serialize } from "./bindings";
import { ActivityView } from "./features/activity/ActivityView";
import { RepoView } from "./features/repos/RepoView";
import { affectedServers, runningItems } from "./features/shell/running";
import { Dialog } from "./features/shell/Dialog";
import { ImportDialog } from "./features/servers/ImportDialog";
import { KeyView } from "./features/servers/KeyView";
import { ReachBanner, type Check } from "./features/servers/ReachBanner";
import { ServerDialog } from "./features/servers/ServerDialog";
import { ServerHeader } from "./features/servers/ServerHeader";
import { ServerList } from "./features/servers/ServerList";
import { ServerSummary } from "./features/servers/ServerSummary";
import { useServers } from "./features/servers/useServers";
import { BottomPanel, type PanelState } from "./features/shell/BottomPanel";
import { FirstRun } from "./features/shell/FirstRun";
import { currentServer, initialNav, openSection, selectServer } from "./features/shell/nav";
import { RunningNow } from "./features/shell/RunningNow";
import { SettingsView } from "./features/shell/SettingsView";
import { Sidebar } from "./features/shell/Sidebar";
import { requestLocalTerminal, requestSsh } from "./features/terminal/openSsh";
import { TerminalWorkspace, type OpenTab } from "./features/terminal/Workspace";
import { useTransfers } from "./features/transfers/useTransfers";
import { useTunnels } from "./features/tunnels/useTunnels";
import { activeProfile, profileLabel, vpnPolicy } from "./features/vpn/policy";
import { useVpn } from "./features/vpn/useVpn";
import { VpnForm } from "./features/vpn/VpnForm";
import type { Drop } from "./features/vpn/VpnProfiles";
import { errorText, t } from "./i18n";

const openTerminal = (s: Server_Serialize) => requestSsh({ id: s.id, name: s.name, env: s.environment });

export default function App() {
  const [nav, setNav] = useState(initialNav);
  const [tabs, setTabs] = useState<OpenTab[]>([]);
  const [panel, setPanel] = useState<PanelState>({ tab: "tunnels", open: null });
  // `{ id: null }` = alta nueva.
  const [dialog, setDialog] = useState<{ id: number | null } | "import" | null>(null);
  // Atado al id: una comprobación lenta de A no debe mostrarse bajo B.
  const [reachOf, setReachOf] = useState<{ id: number; r: Check | "checking" } | null>(null);
  // `{ fixed: null }` = elegir el perfil en el formulario.
  const [vpnDialog, setVpnDialog] = useState<{ fixed: string | null } | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const servers = useServers();
  const vpn = useVpn();
  const tunnels = useTunnels();
  const transfers = useTransfers();

  const server = currentServer(nav, servers.servers);
  const tab = tabs.find((x) => x.id === nav.tabId);
  const reach = reachOf && reachOf.id === server?.id ? reachOf.r : null;
  const select = (id: number) => setNav((n) => selectServer(n, id, tabs));

  const edit = (id: number | null) => {
    vpn.refresh();
    setDialog({ id });
  };

  const check = async (id: number) => {
    setReachOf({ id, r: "checking" });
    const r: Check = await commands.serverCheck(id).catch((e) => ({ error: errorText(e) }));
    setReachOf((cur) => (cur?.id === id ? { id, r } : cur));
  };

  // Soltar un .ovpn en cualquier vista abre Ajustes, donde están sus confirmaciones.
  useEffect(() => {
    const off = tauriEvents.dragDrop.listen(({ payload }) => {
      const path = payload.paths.find((x) => x.endsWith(".ovpn"));
      if (!path) return;
      setNav((n) => openSection(n, "settings"));
      setDrop({ path });
    });
    return () => {
      off.then((f) => f());
    };
  }, []);
  const dropHandled = useCallback(() => setDrop(null), []);
  const { cancel } = vpn;
  const closeVpn = useCallback(() => {
    cancel();
    setVpnDialog(null);
  }, [cancel]);
  const serverIds = useMemo(
    () => (servers.error ? null : new Set(servers.servers.map((s) => s.id))),
    [servers.servers, servers.error],
  );

  const active = activeProfile(vpn.status);
  const items = runningItems(servers.servers, tunnels.tunnels, transfers.transfers, transfers.progress);
  const affected = affectedServers(servers.servers, active, items, tabs);
  const policy = vpnPolicy(server?.vpnProfile ?? null, vpn.status, vpn.profiles);

  return (
    <main className="app">
      <div className="main">
        <Sidebar section={nav.section} onSection={(x) => setNav((n) => openSection(n, x))}>
          <ServerList
            servers={servers.servers}
            selectedId={nav.section === null ? (server?.id ?? null) : null}
            error={servers.error}
            onSelect={select}
            onOpenTerminal={openTerminal}
            onAdd={() => edit(null)}
            onImport={() => setDialog("import")}
          />
          <RunningNow
            vpn={vpn.status}
            failure={vpn.failure?.text ?? null}
            items={items}
            onItem={(x) => {
              select(x.serverId);
              setPanel({ tab: x.kind === "tunnel" ? "tunnels" : "transfers", open: true });
            }}
            onVpn={() => {
              const { state } = vpn.status; // y no `active`: una VPN adoptada puede no traer perfil
              if (state !== "disconnected" && state !== "error") commands.vpnDisconnect();
              else if (vpn.profiles.length > 0) setVpnDialog({ fixed: null });
              else setNav((n) => openSection(n, "settings"));
            }}
          />
        </Sidebar>
        {/* Siempre montada: un push que falla mientras estás en otra vista se ve al volver. */}
        <div className="area" hidden={nav.section !== "repos"}>
          <RepoView />
        </div>
        {nav.section !== null && nav.section !== "repos" && (
          <div className="area section-area">
                        {nav.section === "activity" && <ActivityView />}
            {nav.section === "keys" && <KeyView keys={servers.keys} onChange={servers.refresh} />}
            {nav.section === "settings" && (
              <SettingsView vpn={vpn} pendingDrop={drop} onDropHandled={dropHandled} />
            )}
          </div>
        )}
        {/* Oculta, no desmontada: las terminales siguen vivas (ADR-003). */}
        <div className="area" hidden={nav.section !== null}>
          {server ? (
            <ServerHeader
              key={`header-${server.id}`}
              server={server}
              policy={policy}
              checking={reach === "checking"}
              onCheck={() => check(server.id)}
              onEdit={() => edit(server.id)}
              onOpenTerminal={() => openTerminal(server)}
              onVpn={
                policy.kind === "switch" && nav.tabId !== null
                  ? () => setVpnDialog({ fixed: policy.required })
                  : undefined
              }
            />
          ) : (
            tab && (
              <header className="server-header">
                <div className="ident">
                  <h1>
                    <span className="ellipsis">{tab.label}</span>
                  </h1>
                  {/* Una pestaña ssh cuyo servidor se borró no es local. */}
                  {tab.serverId === null && <p>{t.thisMac}</p>}
                </div>
              </header>
            )
          )}
          {server && reach && reach !== "checking" && (
            <ReachBanner
              result={reach}
              onOpenTerminal={() => openTerminal(server)}
              onDismiss={() => setReachOf(null)}
            />
          )}
          {/* Hasta saber si hay servidores no se decide si abrir una terminal. */}
          {servers.loaded && (
            <TerminalWorkspace
              nav={nav}
              setNav={setNav}
              onTabs={setTabs}
              hidden={nav.section !== null}
              autoOpen={servers.servers.length > 0 || servers.error !== null}
              serverIds={serverIds}
            >
              {server ? (
                <ServerSummary server={server} policy={policy} onOpenTerminal={() => openTerminal(server)}>
                  <VpnForm
                    key={server.vpnProfile}
                    vpn={vpn}
                    fixed={server.vpnProfile}
                    affected={affected}
                  />
                </ServerSummary>
              ) : servers.servers.length === 0 && !servers.error && tabs.length === 0 ? (
                <FirstRun
                  onImport={() => setDialog("import")}
                  onAdd={() => edit(null)}
                  onSection={(x) => setNav((n) => openSection(n, x))}
                  onTerminal={requestLocalTerminal}
                />
              ) : (
                <div className="empty-area">
                  <p>{t.noTerminal}</p>
                </div>
              )}
            </TerminalWorkspace>
          )}
          {server && (
            <BottomPanel
              key={`panel-${server.id}`}
              server={server}
              keys={servers.keys}
              tunnels={tunnels}
              transfers={transfers}
              panel={panel}
              setPanel={setPanel}
            />
          )}
        </div>
      </div>
      {vpnDialog && (
        <Dialog
          title={vpnDialog.fixed && active ? t.vpnSwitchTitle(profileLabel(vpnDialog.fixed)) : t.vpnConnectTitle}
          onClose={closeVpn}
        >
          <VpnForm
            vpn={vpn}
            fixed={vpnDialog.fixed}
            affected={affected}
            onDone={closeVpn}
            onCancel={closeVpn}
          />
        </Dialog>
      )}
      {dialog === "import" && <ImportDialog onDone={servers.refresh} onClose={() => setDialog(null)} />}
      {dialog !== null && dialog !== "import" && (
        <ServerDialog
          server={servers.servers.find((s) => s.id === dialog.id) ?? null}
          keys={servers.keys}
          profiles={vpn.profiles}
          onSaved={async (s) => {
            setDialog(null);
            await servers.refresh();
            select(s.id);
          }}
          onDeleted={async () => {
            setDialog(null);
            await servers.refresh();
            await transfers.refresh(); // su historial se borra con él
          }}
          onKeyAdded={servers.refresh}
          onClose={() => setDialog(null)}
        />
      )}
    </main>
  );
}

import { useCallback, useEffect, useState } from "react";
import { commands, tauriEvents, type Server_Serialize } from "./bindings";
import { ActivityPanel } from "./features/activity/ActivityPanel";
import { ConfigSection } from "./features/config/ConfigSection";
import { ShortcutSetting } from "./features/launcher/ShortcutSetting";
import { RepoPanel } from "./features/repos/RepoPanel";
import { affectedServers, runningItems } from "./features/shell/running";
import { Dialog } from "./features/shell/Dialog";
import { ImportDialog } from "./features/servers/ImportDialog";
import { KeyPanel } from "./features/servers/KeyPanel";
import { ReachBanner, type Check } from "./features/servers/ReachBanner";
import { ServerDialog } from "./features/servers/ServerDialog";
import { ServerHeader } from "./features/servers/ServerHeader";
import { ServerList } from "./features/servers/ServerList";
import { ServerSummary } from "./features/servers/ServerSummary";
import { useServers } from "./features/servers/useServers";
import { BottomPanel, type PanelState } from "./features/shell/BottomPanel";
import { currentServer, initialNav, openSection, selectServer } from "./features/shell/nav";
import { RunningNow } from "./features/shell/RunningNow";
import { Sidebar } from "./features/shell/Sidebar";
import { requestSsh } from "./features/terminal/openSsh";
import { TerminalWorkspace, type OpenTab } from "./features/terminal/Workspace";
import { useTransfers } from "./features/transfers/useTransfers";
import { useTunnels } from "./features/tunnels/useTunnels";
import { activeProfile, profileLabel, vpnPolicy } from "./features/vpn/policy";
import { useVpn } from "./features/vpn/useVpn";
import { VpnForm } from "./features/vpn/VpnForm";
import { VpnProfiles, type Drop } from "./features/vpn/VpnProfiles";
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
  const closeVpn = useCallback(() => setVpnDialog(null), []);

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
        {nav.section !== null && (
          <div className="area section-area">
            {nav.section === "repos" && <RepoPanel />}
            {nav.section === "activity" && <ActivityPanel />}
            {nav.section === "keys" && (
              <aside className="servers">
                <KeyPanel keys={servers.keys} onChange={servers.refresh} />
              </aside>
            )}
            {nav.section === "settings" && (
              <>
                <VpnProfiles vpn={vpn} pendingDrop={drop} onDropHandled={dropHandled} />
                <ShortcutSetting />
                <ConfigSection />
              </>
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
          <TerminalWorkspace nav={nav} setNav={setNav} onTabs={setTabs} hidden={nav.section !== null} autoOpen>
            {server ? (
              <ServerSummary server={server} policy={policy} onOpenTerminal={() => openTerminal(server)}>
                <VpnForm
                  key={server.vpnProfile}
                  status={vpn.status}
                  profiles={vpn.profiles}
                  fixed={server.vpnProfile}
                  affected={affected}
                />
              </ServerSummary>
            ) : (
              <div className="empty-area">
                <p>{t.noTerminal}</p>
              </div>
            )}
          </TerminalWorkspace>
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
            status={vpn.status}
            profiles={vpn.profiles}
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
          }}
          onKeyAdded={servers.refresh}
          onClose={() => setDialog(null)}
        />
      )}
    </main>
  );
}

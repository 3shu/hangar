import { useState } from "react";
import { commands, type Server_Serialize } from "./bindings";
import { ActivityPanel } from "./features/activity/ActivityPanel";
import { ConfigSection } from "./features/config/ConfigSection";
import { ShortcutSetting } from "./features/launcher/ShortcutSetting";
import { RepoPanel } from "./features/repos/RepoPanel";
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
import { runningItems } from "./features/shell/running";
import { Sidebar } from "./features/shell/Sidebar";
import { requestSsh } from "./features/terminal/openSsh";
import { TerminalWorkspace, type OpenTab } from "./features/terminal/Workspace";
import { useTransfers } from "./features/transfers/useTransfers";
import { useTunnels } from "./features/tunnels/useTunnels";
import { disconnectAndWait } from "./features/vpn/io";
import { vpnPolicy } from "./features/vpn/policy";
import { useVpn } from "./features/vpn/useVpn";
import { VpnBar } from "./features/vpn/VpnBar";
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

  const switchVpn = async (id: number, required: string, active: string | null) => {
    try {
      if (active) await disconnectAndWait();
      await commands.vpnConnect(required, null, null, null, false);
    } catch (e) {
      setReachOf({ id, r: { error: errorText(e) } });
    }
  };

  const policy = vpnPolicy(server?.vpnProfile ?? null, vpn.status, vpn.profiles);

  return (
    <main className="app">
      <VpnBar />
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
            items={runningItems(servers.servers, tunnels.tunnels, transfers.transfers, transfers.progress)}
            onItem={(x) => {
              select(x.serverId);
              setPanel({ tab: x.kind === "tunnel" ? "tunnels" : "transfers", open: true });
            }}
            onVpn={() => commands.vpnDisconnect()}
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
              onVpn={() => {
                if (policy.kind === "switch") switchVpn(server.id, policy.required, policy.active);
              }}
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
              <ServerSummary server={server} onOpenTerminal={() => openTerminal(server)} />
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

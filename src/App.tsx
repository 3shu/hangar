import { ActivityPanel } from "./features/activity/ActivityPanel";
import { ConfigSection } from "./features/config/ConfigSection";
import { ShortcutSetting } from "./features/launcher/ShortcutSetting";
import { RepoPanel } from "./features/repos/RepoPanel";
import { ServerPanel } from "./features/servers/ServerPanel";
import { TerminalWorkspace } from "./features/terminal/Workspace";
import { useServers } from "./features/servers/useServers";
import { useTransfers } from "./features/transfers/useTransfers";
import { useTunnels } from "./features/tunnels/useTunnels";
import { VpnBar } from "./features/vpn/VpnBar";
import { useVpn } from "./features/vpn/useVpn";

export default function App() {
  const servers = useServers();
  const vpn = useVpn();
  const tunnels = useTunnels();
  const transfers = useTransfers();
  return (
    <main className="app">
      <VpnBar />
      <div className="main">
        <div className="side">
          <ServerPanel data={servers} vpnData={vpn} tunnels={tunnels} transfers={transfers} />
          <RepoPanel />
          <ActivityPanel />
          <ShortcutSetting />
          <ConfigSection />
        </div>
        <TerminalWorkspace />
      </div>
    </main>
  );
}

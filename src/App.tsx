import { ActivityPanel } from "./features/activity/ActivityPanel";
import { ConfigSection } from "./features/config/ConfigSection";
import { ShortcutSetting } from "./features/launcher/ShortcutSetting";
import { RepoPanel } from "./features/repos/RepoPanel";
import { ServerPanel } from "./features/servers/ServerPanel";
import { TerminalWorkspace } from "./features/terminal/Workspace";
import { VpnBar } from "./features/vpn/VpnBar";

export default function App() {
  return (
    <main className="app">
      <VpnBar />
      <div className="main">
        <div className="side">
          <ServerPanel />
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

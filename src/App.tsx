import { ServerPanel } from "./features/servers/ServerPanel";
import { TerminalWorkspace } from "./features/terminal/Workspace";
import { VpnBar } from "./features/vpn/VpnBar";
import "./styles.css";

export default function App() {
  return (
    <main className="app">
      <VpnBar />
      <div className="main">
        <ServerPanel />
        <TerminalWorkspace />
      </div>
    </main>
  );
}

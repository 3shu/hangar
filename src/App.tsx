import { TerminalWorkspace } from "./features/terminal/Workspace";
import { VpnBar } from "./features/vpn/VpnBar";
import "./styles.css";

export default function App() {
  return (
    <main className="app">
      <VpnBar />
      <TerminalWorkspace />
    </main>
  );
}

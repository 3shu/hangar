import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { Compact } from "./features/tray/Compact";
import { Launcher } from "./features/launcher/Launcher";
import { TermWindow } from "./features/terminal/TermWindow";
import { initLanguage } from "./i18n";
import "./styles.css";

// Un solo index.html: la vista depende de la ventana (ADR-013). `term-<servidor>-<n>`.
function View() {
  const label = getCurrentWindow().label;
  if (label === "compact") return <Compact />;
  if (label === "launcher") return <Launcher />;
  const term = /^term-(\d+)-\d+$/.exec(label);
  if (term) return <TermWindow serverId={Number(term[1])} />;
  return <App />;
}

initLanguage().then(() =>
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <View />
    </React.StrictMode>,
  ),
);

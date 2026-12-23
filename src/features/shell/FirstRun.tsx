import { t } from "../../i18n";
import type { Section } from "./nav";

interface Props {
  onImport: () => void;
  onAdd: () => void;
  onSection: (s: Section) => void;
  onTerminal: () => void;
}

/** Sin servidores ni terminales: por dónde empezar. */
export function FirstRun({ onImport, onAdd, onSection, onTerminal }: Props) {
  const steps: [string, string, string, () => void][] = [
    [t.vpnProfiles, t.firstRunVpn, t.vpnImportProfile, () => onSection("settings")],
    [t.repos, t.firstRunRepos, t.repoAdd, () => onSection("repos")],
    [t.localTerminal, t.firstRunTerminal, t.newTerminal, onTerminal],
  ];
  return (
    <div className="empty-area">
      <div className="card first-run">
        <h1>{t.firstRunTitle}</h1>
        <p className="hint">{t.firstRunHint}</p>
        <div className="actions wrap">
          <button type="button" className="btn primary" onClick={onImport}>
            {t.serverImport}
          </button>
          <button type="button" className="btn" onClick={onAdd}>
            {t.serverAdd}
          </button>
        </div>
        <ul>
          {steps.map(([title, hint, action, run]) => (
            <li key={title}>
              <div>
                <h2>{title}</h2>
                <p className="hint">{hint}</p>
              </div>
              <button type="button" className="btn" onClick={run}>
                {action}
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

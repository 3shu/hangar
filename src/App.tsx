import { useEffect, useState } from "react";
import { commands, type AppInfo } from "./bindings";
import { t } from "./i18n";

export default function App() {
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    commands.appInfo().then(setInfo, (e) => setError(String(e)));
  }, []);

  return (
    <main style={{ fontFamily: "system-ui", padding: 32 }}>
      <h1>Hangar</h1>
      {info && <p data-testid="app-info">{t.appVersion(info.name, info.version)}</p>}
      {error && <p role="alert">{t.error(error)}</p>}
    </main>
  );
}

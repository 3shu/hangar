import { useCallback, useEffect, useState } from "react";
import { commands, type Activity, type Module } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";

const MODULES: Module[] = ["vpn", "ssh", "tunnel", "transfer", "git", "server", "config"];

/** Activity Center (ADR-015): historial redactado y retención configurable. */
export function ActivityPanel() {
  const [items, setItems] = useState<Activity[]>([]);
  const [module, setModule] = useState<Module | null>(null);
  const [days, setDays] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  const load = useCallback(() => {
    commands
      .activityList(module, 200)
      .then(setItems)
      .catch((e) => setNotice(t.error(errorText(e))));
  }, [module]);

  useEffect(() => {
    load();
    // Se recarga al volver a la ventana: sin eventos en vivo (ADR-015).
    window.addEventListener("focus", load);
    window.addEventListener(DATA_CHANGED, load);
    return () => {
      window.removeEventListener("focus", load);
      window.removeEventListener(DATA_CHANGED, load);
    };
  }, [load]);

  useEffect(() => {
    commands.activityRetention().then((d) => setDays(String(d)));
  }, []);

  const act = async (f: () => Promise<unknown>) => {
    try {
      await f();
      setNotice(null);
      load();
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  return (
    <aside className="servers repos activity">
      <header>
        <span>{t.activity}</span>
        <span>
          <button onClick={load} title={t.activityRefresh} aria-label={t.activityRefresh}>
            ↻
          </button>
          <button
            onClick={() => act(commands.activityClear)}
            title={t.activityClear}
            aria-label={t.activityClear}
          >
            ⌫
          </button>
        </span>
      </header>
      <div className="server-form">
        <select
          value={module ?? ""}
          aria-label={t.activityFilter}
          onChange={(e) => setModule((e.target.value || null) as Module | null)}
        >
          <option value="">{t.activityAll}</option>
          {MODULES.map((m) => (
            <option key={m} value={m}>
              {t.activityModule[m]}
            </option>
          ))}
        </select>
      </div>
      <ul>
        {items.length === 0 && <li className="empty">{t.activityNone}</li>}
        {items.map((a) => (
          <li key={a.id} className={`activity-item ${a.status}`}>
            <span className="repo-path">{new Date(a.at * 1000).toLocaleString()}</span>
            <span>
              {t.activityModule[a.module]} · {t.activityAction[a.action]}
              {a.entity && <> · {a.entity}</>}
            </span>
            {a.detail && <span className="activity-detail">{describeMsg(a.detail)}</span>}
          </li>
        ))}
      </ul>
      <form
        className="server-form row"
        onSubmit={(e) => {
          e.preventDefault();
          act(async () => setDays(String(await commands.activitySetRetention(Number(days)))));
        }}
      >
        <label className="inline">
          {t.activityRetention}{" "}
          <input type="number" min={1} max={3650} value={days} onChange={(e) => setDays(e.target.value)} />
        </label>
        <button type="submit">{t.save}</button>
      </form>
      {notice && <p className="error">{notice}</p>}
    </aside>
  );
}

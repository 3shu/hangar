import { useCallback, useEffect, useState } from "react";
import { commands, type Activity, type Module } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";
import { Status } from "../shell/icons";

const MODULES: Module[] = ["vpn", "ssh", "tunnel", "transfer", "git", "server", "config"];

/** Activity Center (ADR-015): historial redactado. */
export function ActivityView() {
  const [items, setItems] = useState<Activity[]>([]);
  const [module, setModule] = useState<Module | null>(null);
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
    <section className="section" aria-label={t.activity}>
      <header className="section-head">
        <h1>{t.activity}</h1>
        <select
          className="select"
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
        <button type="button" className="btn" onClick={load}>
          {t.activityRefresh}
        </button>
        <button type="button" className="btn" disabled={items.length === 0} onClick={() => act(commands.activityClear)}>
          {t.activityClear}
        </button>
      </header>
      {notice && (
        <p role="alert" className="error section-note">
          {notice}
        </p>
      )}
      <div className="table-area">
        <table>
          <thead>
            <tr>
              <th scope="col">{t.activityColumns.time}</th>
              <th scope="col">{t.activityColumns.module}</th>
              <th scope="col">{t.activityColumns.event}</th>
              <th scope="col">{t.activityColumns.item}</th>
              <th scope="col">{t.activityColumns.detail}</th>
            </tr>
          </thead>
          <tbody>
            {items.length === 0 && (
              <tr>
                <td colSpan={5} className="hint">
                  {t.activityNone}
                </td>
              </tr>
            )}
            {items.map((a) => (
              <tr key={a.id}>
                <td>{new Date(a.at * 1000).toLocaleString()}</td>
                <td>{t.activityModule[a.module]}</td>
                <td>
                  <span className={a.status === "error" ? "state error-text" : "state"}>
                    {a.status === "error" && <Status tone="error" />}
                    {t.activityAction[a.action]}
                  </span>
                </td>
                <td>{a.entity}</td>
                <td>{a.detail && describeMsg(a.detail)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

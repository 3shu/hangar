import { useState } from "react";
import { commands, type AppError, type Counts, type ImportSummary } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";

/** Evento del DOM tras importar: los paneles con listas cargadas al montarse las recargan. */
export const DATA_CHANGED = "hangar:data-changed";

const KINDS: (keyof Counts)[] = ["servers", "keys", "tunnels", "repositories", "settings"];

/** Exportar e importar la configuración (ADR-016). */
export function ConfigSection() {
  const [path, setPath] = useState("");
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [summary, setSummary] = useState<ImportSummary | null>(null);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setConfirm(null);
    setNotice(null);
    setSummary(null);
    try {
      await f();
    } catch (e) {
      if ((e as Partial<AppError>).kind === "NeedsConfirmation") setConfirm(errorText(e));
      else setNotice(t.error(errorText(e)));
    } finally {
      setBusy(false);
    }
  };

  const exportTo = (overwrite: boolean) =>
    run(async () => {
      await commands.configExport(path.trim(), overwrite);
      setNotice(t.configExported);
    });

  const counts = (c: Counts) =>
    KINDS.filter((k) => c[k] > 0)
      .map((k) => `${c[k]} ${t.configKind[k]}`)
      .join(", ") || "0";

  return (
    <aside className="servers repos config">
      <header>
        <span>{t.config}</span>
      </header>
      <div className="server-form">
        <input
          value={path}
          placeholder={t.configPlaceholder}
          aria-label={t.configPlaceholder}
          onChange={(e) => {
            setPath(e.target.value);
            setConfirm(null);
          }}
        />
        {confirm !== null ? (
          <div className="row">
            <button type="button" className="danger" disabled={busy} onClick={() => exportTo(true)}>
              {t.configOverwrite}
            </button>
            <button type="button" onClick={() => setConfirm(null)}>
              {t.cancel}
            </button>
          </div>
        ) : (
          <div className="row">
            <button type="button" disabled={busy || !path.trim()} onClick={() => exportTo(false)}>
              {t.configExport}
            </button>
            <button
              type="button"
              disabled={busy || !path.trim()}
              onClick={() =>
              run(async () => {
                setSummary(await commands.configImport(path.trim()));
                window.dispatchEvent(new Event(DATA_CHANGED));
              })
            }
            >
              {t.configImport}
            </button>
          </div>
        )}
        {confirm !== null && <p className="notice">{t.transferConfirmHint(confirm)}</p>}
        {notice && <p className="notice">{notice}</p>}
        {summary && (
          <div className="notice">
            <div>
              {t.configAdded}: {counts(summary.added)}
            </div>
            <div>
              {t.configSkipped}: {counts(summary.skipped)}
            </div>
            {summary.warnings.map((w, i) => (
              <div key={i} className="error">
                {describeMsg(w)}
              </div>
            ))}
          </div>
        )}
      </div>
    </aside>
  );
}

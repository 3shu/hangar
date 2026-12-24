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
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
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
      else setNotice({ text: t.error(errorText(e)), error: true });
    } finally {
      setBusy(false);
    }
  };

  const exportTo = (overwrite: boolean) =>
    run(async () => {
      await commands.configExport(path.trim(), overwrite);
      setNotice({ text: t.configExported, error: false });
    });

  const counts = (c: Counts) =>
    KINDS.filter((k) => c[k] > 0)
      .map((k) => `${c[k]} ${t.configKind[k]}`)
      .join(", ") || "0";

  return (
    <section className="setting" aria-labelledby="config-title">
      <h2 id="config-title">{t.config}</h2>
      <p className="hint">{t.configHint}</p>
      <div className="form inline-form">
        <input
          value={path}
          placeholder={t.configPlaceholder}
          aria-label={t.configPlaceholder}
          spellCheck={false}
          onChange={(e) => {
            setPath(e.target.value);
            setConfirm(null);
          }}
        />
        <button type="button" className="btn" disabled={busy || !path.trim()} onClick={() => exportTo(false)}>
          {t.configExport}
        </button>
        <button
          type="button"
          className="btn"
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
      {confirm !== null && (
        <div role="alert" className="ask">
          <p>{t.transferConfirmHint(confirm)}</p>
          <div className="actions">
            <button type="button" className="btn danger" disabled={busy} onClick={() => exportTo(true)}>
              {t.configOverwrite}
            </button>
            <button type="button" className="btn" onClick={() => setConfirm(null)}>
              {t.cancel}
            </button>
          </div>
        </div>
      )}
      {notice && (
        <p role={notice.error ? "alert" : "status"} className={notice.error ? "error" : "hint"}>
          {notice.text}
        </p>
      )}
      {summary && (
        <div role="status">
          <p>
            {t.configAdded}: {counts(summary.added)}
          </p>
          <p>
            {t.configSkipped}: {counts(summary.skipped)}
          </p>
          {summary.warnings.map((w, i) => (
            <p key={i} className="error">
              {describeMsg(w)}
            </p>
          ))}
        </div>
      )}
    </section>
  );
}

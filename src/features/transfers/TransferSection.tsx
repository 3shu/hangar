import { useState } from "react";
import { commands, type AppError, type Direction, type TransferInput, type TransferStatus } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { Status, type Tone } from "../shell/icons";
import { describeTransfer, formatBytes } from "./format";
import type { TransfersData } from "./useTransfers";

const TONE: Record<TransferStatus, Tone> = { running: "busy", completed: "on", failed: "error", canceled: "off" };

/** Transferencias rsync del servidor seleccionado (spec 7.5): lanzar, progreso,
 *  cancelar e historial. */
export function TransferSection({ serverId, data }: { serverId: number; data: TransfersData }) {
  const list = data.transfers.filter((x) => x.serverId === serverId);
  const [form, setForm] = useState<{ direction: Direction; localPath: string; remotePath: string } | null>(null);
  // Mensaje de NeedsConfirmation (Production): repetir con `confirmed`.
  const [confirm, setConfirm] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const start = async (confirmed: boolean) => {
    if (!form) return;
    setConfirm(null);
    setNotice(null);
    const input: TransferInput = {
      serverId,
      direction: form.direction,
      localPath: form.localPath.trim(),
      remotePath: form.remotePath.trim(),
    };
    try {
      await commands.transferStart(input, confirmed);
      setForm(null);
      await data.refresh();
    } catch (e) {
      const err = e as Partial<AppError>;
      if (err.kind === "NeedsConfirmation") setConfirm(errorText(e));
      else setNotice(t.error(errorText(e)));
    }
  };

  const cancel = async (id: number) => {
    try {
      await commands.transferCancel(id);
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const set = (patch: Partial<NonNullable<typeof form>>) => {
    setConfirm(null); // la confirmación era para lo anterior
    setForm((f) => f && { ...f, ...patch });
  };

  return (
    <>
      <div className="pane-head">
        <h2>{t.transfers}</h2>
        {!form && (
          <button
            type="button"
            className="btn small"
            onClick={() => setForm({ direction: "upload", localPath: "", remotePath: "" })}
          >
            {t.transferAdd}
          </button>
        )}
      </div>

      {form && (
        <form
          className="form"
          onSubmit={(e) => {
            e.preventDefault();
            start(false);
          }}
        >
          <div className="row wrap">
          <label>
            {t.transferDirectionLabel}
            <select value={form.direction} onChange={(e) => set({ direction: e.target.value as Direction })}>
              <option value="upload">{t.transferDirection.upload}</option>
              <option value="download">{t.transferDirection.download}</option>
            </select>
          </label>
          <label>
            {t.transferLocal}
            <input
              value={form.localPath}
              onChange={(e) => set({ localPath: e.target.value })}
              placeholder="/Users/…/dist/"
              required
              spellCheck={false}
            />
          </label>
          <label>
            {t.transferRemote}
            <input
              value={form.remotePath}
              onChange={(e) => set({ remotePath: e.target.value })}
              placeholder="/var/www/app"
              required
              spellCheck={false}
            />
          </label>
          </div>
          <p className="hint">{t.transferSlashHint}</p>
          {confirm !== null ? (
            <div className="actions">
              <p role="alert" className="error-text state">
                <Status tone="error" />
                {t.transferConfirmHint(confirm)}
              </p>
              <span className="spacer" />
              <button type="button" className="btn danger" onClick={() => start(true)}>
                {t.transferConfirm}
              </button>
              <button type="button" className="btn" onClick={() => setConfirm(null)}>
                {t.cancel}
              </button>
            </div>
          ) : (
            <div className="actions">
              <button type="submit" className="btn primary">
                {t.transferStart}
              </button>
              <button type="button" className="btn" onClick={() => setForm(null)}>
                {t.cancel}
              </button>
            </div>
          )}
        </form>
      )}

      {!form && (
        <ul className="rows">
          {list.length === 0 && <li className="hint">{t.transferNone}</li>}
          {list.map((x) => {
            const p = data.progress.get(x.id);
            return (
              <li key={x.id}>
                <span className={x.status === "failed" ? "name error-text" : "name"}>
                  <Status tone={TONE[x.status]} />
                  {t.transferStatus[x.status]}
                </span>
                <span className="mono grow">{describeTransfer(x)}</span>
                {x.status === "running" ? (
                  <>
                    <progress max={100} value={p?.percent ?? 0} aria-label={t.transferStatus.running} />
                    <span className="state">
                      {p ? `${p.percent}% · ${formatBytes(p.bytes)} · ${p.rate} · ${p.eta}` : "0%"}
                    </span>
                    <button type="button" className="btn small" onClick={() => cancel(x.id)}>
                      {t.transferCancel}
                    </button>
                  </>
                ) : (
                  <span className={x.error ? "state error-text" : "state"}>
                    {x.error ? describeMsg(x.error) : formatBytes(x.bytes)} ·{" "}
                    {new Date(x.startedAt * 1000).toLocaleString()}
                  </span>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {(notice ?? data.error) && (
        <p role="alert" className="error">
          {notice ?? t.error(data.error!)}
        </p>
      )}
    </>
  );
}

import { useCallback, useEffect, useState } from "react";
import {
  commands,
  events,
  type AppError,
  type Direction,
  type Progress,
  type TransferInput,
  type Transfer_Serialize,
} from "../../bindings";
import { t } from "../../i18n";
import { describeTransfer, formatBytes } from "./format";

const message = (e: unknown) => (e as Partial<AppError>)?.message ?? String(e);

/** Transferencias rsync del servidor seleccionado (spec 7.5): lanzar, progreso,
 *  cancelar e historial. */
export function TransferSection({ serverId }: { serverId: number }) {
  const [list, setList] = useState<Transfer_Serialize[]>([]);
  const [progress, setProgress] = useState(new Map<number, Progress>());
  const [form, setForm] = useState<{ direction: Direction; localPath: string; remotePath: string } | null>(null);
  // Mensaje de NeedsConfirmation (Production): repetir con `confirmed`.
  const [confirm, setConfirm] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setList((await commands.transferList()).filter((x) => x.serverId === serverId));
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  }, [serverId]);

  useEffect(() => {
    setForm(null);
    setConfirm(null);
    setNotice(null);
    refresh();
  }, [refresh]);

  useEffect(() => {
    const offP = events.transferProgress.listen(({ payload }) =>
      setProgress((m) => new Map(m).set(payload.id, payload.progress)),
    );
    const offF = events.transferFinished.listen(({ payload }) => {
      setProgress((m) => {
        const n = new Map(m);
        n.delete(payload.id);
        return n;
      });
      refresh();
    });
    return () => {
      offP.then((f) => f());
      offF.then((f) => f());
    };
  }, [refresh]);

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
      await refresh();
    } catch (e) {
      const err = e as Partial<AppError>;
      if (err.kind === "NeedsConfirmation") setConfirm(err.message ?? "");
      else setNotice(t.error(message(e)));
    }
  };

  const cancel = async (id: number) => {
    try {
      await commands.transferCancel(id);
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const set = (patch: Partial<NonNullable<typeof form>>) => setForm((f) => f && { ...f, ...patch });

  return (
    <section className="tunnels transfers">
      <header>
        <span>{t.transfers}</span>
        <button
          onClick={() => setForm({ direction: "upload", localPath: "", remotePath: "" })}
          title={t.transferAdd}
          aria-label={t.transferAdd}
        >
          +
        </button>
      </header>

      {form && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            start(false);
          }}
        >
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
          <small>{t.transferSlashHint}</small>
          {confirm !== null ? (
            <div className="row">
              <button type="button" className="danger" onClick={() => start(true)}>
                {t.transferConfirm}
              </button>
              <button type="button" onClick={() => setConfirm(null)}>
                {t.cancel}
              </button>
            </div>
          ) : (
            <div className="row">
              <button type="submit">{t.transferStart}</button>
              <button type="button" onClick={() => setForm(null)}>
                {t.cancel}
              </button>
            </div>
          )}
          {confirm !== null && <p className="notice">{t.transferConfirmHint(confirm)}</p>}
        </form>
      )}

      <ul>
        {list.length === 0 && <li className="empty">{t.transferNone}</li>}
        {list.map((x) => {
          const p = progress.get(x.id);
          return (
            <li key={x.id}>
              <div className="tunnel-head">
                <span className={`transfer-status ${x.status}`}>{t.transferStatus[x.status]}</span>
              </div>
              <small title={describeTransfer(x)}>{describeTransfer(x)}</small>
              {x.status === "running" && (
                <>
                  <progress max={100} value={p?.percent ?? 0} aria-label={t.transferStatus.running} />
                  {p && (
                    <small>
                      {p.percent}% · {formatBytes(p.bytes)} · {p.rate} · {p.eta}
                    </small>
                  )}
                  <div className="row">
                    <button onClick={() => cancel(x.id)}>{t.transferCancel}</button>
                  </div>
                </>
              )}
              {x.status !== "running" && (
                <small>
                  {formatBytes(x.bytes)} · {new Date(x.startedAt * 1000).toLocaleString()}
                </small>
              )}
              {x.error && <small className="tunnel-state failed">{x.error}</small>}
            </li>
          );
        })}
      </ul>
      {notice && <p className="notice">{notice}</p>}
    </section>
  );
}

import { useCallback, useEffect, useState } from "react";
import { commands, type Repo, type RepoStatus_Serialize, type SyncOp } from "../../bindings";
import { errorText, t } from "../../i18n";
import { requestRepoTerminal } from "../terminal/openSsh";
import { DATA_CHANGED } from "../config/ConfigSection";
import { describeStatus } from "./format";

const OPS: SyncOp[] = ["fetch", "pull", "push"];

/** Repositorios Git (ADR-011): registro, escaneo, estado, fetch/pull/push y accesos. */
export function RepoPanel() {
  const [repos, setRepos] = useState<Repo[]>([]);
  const [selected, setSelected] = useState<number | null>(null);
  // Atado al id: un estado lento de A no debe mostrarse bajo B.
  const [status, setStatus] = useState<{ id: number; s: RepoStatus_Serialize } | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [adding, setAdding] = useState<string | null>(null);
  const [scan, setScan] = useState<{ root: string; found: string[] | null; picked: string[] } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setRepos(await commands.repoList());
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    return () => window.removeEventListener(DATA_CHANGED, refresh);
  }, [refresh]);

  /** Ejecuta una acción con el panel ocupado y el error como aviso. */
  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setNotice(null);
    try {
      await f();
    } catch (e) {
      setNotice(t.error(errorText(e)));
    } finally {
      setBusy(false);
    }
  };

  const loadStatus = (id: number) => run(async () => setStatus({ id, s: await commands.repoStatus(id) }));

  const select = (id: number) => {
    setSelected(id);
    setAdding(null);
    setScan(null);
    loadStatus(id);
  };

  const add = (paths: string[]) =>
    run(async () => {
      try {
        for (const p of paths) await commands.repoAdd(p.trim());
      } finally {
        await refresh(); // también los que entraron antes de un fallo
      }
      setAdding(null);
      setScan(null);
    });

  const sync = (id: number, op: SyncOp) =>
    run(async () => {
      setStatus({ id, s: await commands.repoSync(id, op) });
      setNotice(t.repoDone(t.repoOp[op]));
    });

  const remove = (id: number) =>
    run(async () => {
      await commands.repoDelete(id);
      setSelected(null);
      await refresh();
    });

  const repo = repos.find((r) => r.id === selected);
  const st = status && status.id === selected ? status.s : null;
  return (
    <aside className="servers repos">
      <header>
        <span>{t.repos}</span>
        <span>
          <button
            onClick={() => {
              setAdding(null);
              setScan({ root: "", found: null, picked: [] });
            }}
            title={t.repoScan}
            aria-label={t.repoScan}
          >
            ⌕
          </button>
          <button
            onClick={() => {
              setScan(null);
              setAdding("");
            }}
            title={t.repoAdd}
            aria-label={t.repoAdd}
          >
            +
          </button>
        </span>
      </header>
      <ul>
        {repos.length === 0 && <li className="empty">{t.repoNone}</li>}
        {repos.map((r) => (
          <li key={r.id}>
            <button className={r.id === selected ? "selected" : ""} onClick={() => select(r.id)} title={r.path}>
              <span className="server-name">{r.name}</span>
            </button>
          </li>
        ))}
      </ul>

      {adding !== null && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            add([adding]);
          }}
        >
          <input
            autoFocus
            value={adding}
            placeholder={t.repoAddPlaceholder}
            aria-label={t.repoAddPlaceholder}
            onChange={(e) => setAdding(e.target.value)}
          />
          <div className="row">
            <button type="submit" disabled={busy || !adding.trim()}>
              {t.save}
            </button>
            <button type="button" onClick={() => setAdding(null)}>
              {t.cancel}
            </button>
          </div>
        </form>
      )}

      {scan && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            run(async () => setScan({ ...scan, found: await commands.repoScan(scan.root.trim()), picked: [] }));
          }}
        >
          <input
            autoFocus
            value={scan.root}
            placeholder={t.repoScanPlaceholder}
            aria-label={t.repoScanPlaceholder}
            onChange={(e) => setScan({ root: e.target.value, found: null, picked: [] })}
          />
          {scan.found?.length === 0 && <p className="notice">{t.repoScanNone}</p>}
          {scan.found?.map((p) => (
            <label key={p} className="inline" title={p}>
              <input
                type="checkbox"
                checked={scan.picked.includes(p)}
                onChange={() =>
                  setScan({
                    ...scan,
                    picked: scan.picked.includes(p) ? scan.picked.filter((x) => x !== p) : [...scan.picked, p],
                  })
                }
              />{" "}
              {p.split("/").pop()}
            </label>
          ))}
          <div className="row">
            {scan.found?.length ? (
              <button type="button" disabled={busy || scan.picked.length === 0} onClick={() => add(scan.picked)}>
                {t.repoAddPicked}
              </button>
            ) : (
              <button type="submit" disabled={busy || !scan.root.trim()}>
                {t.repoScanRun}
              </button>
            )}
            <button type="button" onClick={() => setScan(null)}>
              {t.cancel}
            </button>
          </div>
        </form>
      )}

      {repo && adding === null && !scan && (
        <div className="server-form">
          <span className="repo-path">{repo.path}</span>
          <span title={t.repoStatusHint}>{st ? describeStatus(st) : "…"}</span>
          {st?.upstream && <span className="repo-path">→ {st.upstream}</span>}
          <div className="repo-actions">
            {OPS.map((op) => (
              <button key={op} disabled={busy} onClick={() => sync(repo.id, op)}>
                {t.repoOp[op]}
              </button>
            ))}
            <button disabled={busy} onClick={() => loadStatus(repo.id)} title={t.repoRefresh} aria-label={t.repoRefresh}>
              ↻
            </button>
          </div>
          <div className="repo-actions">
            <button onClick={() => run(() => commands.repoOpenEditor(repo.id).then(() => {}))}>{t.repoEditor}</button>
            <button onClick={() => requestRepoTerminal({ id: repo.id, name: repo.name })}>{t.repoTerminal}</button>
            <button className="danger" disabled={busy} onClick={() => remove(repo.id)}>
              {t.repoRemove}
            </button>
          </div>
        </div>
      )}
      {notice && <p className="notice">{notice}</p>}
    </aside>
  );
}

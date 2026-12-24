import { useCallback, useEffect, useState } from "react";
import { commands, type Repo, type RepoStatus_Serialize, type SyncOp } from "../../bindings";
import { errorText, t } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";
import { Dialog } from "../shell/Dialog";
import { Status } from "../shell/icons";
import { PickList, SplitView } from "../shell/SplitView";
import { requestRepoTerminal } from "../terminal/openSsh";

const OPS: SyncOp[] = ["fetch", "pull", "push"];

/** Repositorios Git (ADR-011): registro, escaneo, estado, fetch/pull/push y accesos. */
export function RepoView() {
  const [repos, setRepos] = useState<Repo[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  // Atado al id: un estado lento de A no debe mostrarse bajo B.
  const [status, setStatus] = useState<{ id: number; s: RepoStatus_Serialize } | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  const [dialog, setDialog] = useState<"add" | "scan" | null>(null);

  const refresh = useCallback(async () => {
    try {
      setRepos(await commands.repoList());
    } catch (e) {
      setNotice({ text: t.error(errorText(e)), error: true });
    }
    setLoaded(true);
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    return () => window.removeEventListener(DATA_CHANGED, refresh);
  }, [refresh]);

  /** Ejecuta una acción con la vista ocupada y el error como aviso. */
  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setNotice(null);
    try {
      await f();
    } catch (e) {
      setNotice({ text: t.error(errorText(e)), error: true });
    } finally {
      setBusy(false);
    }
  };

  const loadStatus = (id: number) => run(async () => setStatus({ id, s: await commands.repoStatus(id) }));

  const sync = (id: number, op: SyncOp) =>
    run(async () => {
      setStatus({ id, s: await commands.repoSync(id, op) });
      setNotice({ text: t.repoDone(t.repoOp[op]), error: false });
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
    <SplitView
      title={t.repos}
      actions={
        <>
          <button type="button" className="btn" onClick={() => setDialog("scan")}>
            {t.repoScan}
          </button>
          <button type="button" className="btn primary" onClick={() => setDialog("add")}>
            {t.repoAdd}
          </button>
        </>
      }
      list={
        <PickList
          items={repos}
          selected={selected}
          empty={loaded ? t.repoNone : ""}
          onSelect={(id) => {
            setSelected(id);
            loadStatus(id);
          }}
        />
      }
    >
      {repo ? (
        <>
          <h2>{repo.name}</h2>
          <p className="mono hint wrap-any">{repo.path}</p>
          <div className="actions wrap">
            {OPS.map((op) => (
              <button key={op} type="button" className="btn" disabled={busy} onClick={() => sync(repo.id, op)}>
                {t.repoOp[op]}
              </button>
            ))}
            <button type="button" className="btn" disabled={busy} onClick={() => loadStatus(repo.id)}>
              {t.repoRefresh}
            </button>
            <span className="spacer" />
            <button
              type="button"
              className="btn"
              onClick={() => run(() => commands.repoOpenEditor(repo.id).then(() => {}))}
            >
              {t.repoEditor}
            </button>
            <button
              type="button"
              className="btn"
              onClick={() => requestRepoTerminal({ id: repo.id, name: repo.name })}
            >
              {t.repoTerminal}
            </button>
          </div>
          {notice && (
            <p role={notice.error ? "alert" : "status"} className={notice.error ? "error" : "hint"}>
              {notice.text}
            </p>
          )}
          {st && (
            <dl className="facts">
              {(
                [
                  [t.repoBranch, st.branch ?? "HEAD"],
                  [t.repoUpstream, st.upstream ?? "—"],
                  [t.repoAhead, st.ahead],
                  [t.repoBehind, st.behind],
                  [t.repoChanged, st.changed],
                  [t.repoUntracked, st.untracked],
                ] as const
              ).map(([k, v]) => (
                <div key={k}>
                  <dt>{k}</dt>
                  <dd>{v}</dd>
                </div>
              ))}
              <div>
                <dt>{t.repoConflicts}</dt>
                <dd className={st.conflicts ? "error-text state" : undefined}>
                  {st.conflicts > 0 && <Status tone="error" />}
                  {st.conflicts}
                </dd>
              </div>
            </dl>
          )}
          <div className="actions">
            <button type="button" className="btn danger" disabled={busy} onClick={() => remove(repo.id)}>
              {t.repoRemove}
            </button>
          </div>
        </>
      ) : (
        <>
          {repos.length > 0 && <p className="hint">{t.repoPick}</p>}
          {notice?.error && (
            <p role="alert" className="error">
              {notice.text}
            </p>
          )}
        </>
      )}
      {dialog && <AddRepos scan={dialog === "scan"} onAdded={refresh} onClose={() => setDialog(null)} />}
    </SplitView>
  );
}

/** Añadir una carpeta, o buscar repositorios dentro de ella y elegir. */
function AddRepos({ scan, onAdded, onClose }: { scan: boolean; onAdded: () => Promise<void>; onClose: () => void }) {
  const [path, setPath] = useState("");
  const [found, setFound] = useState<string[] | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(t.error(errorText(e)));
      setBusy(false);
      return;
    }
    setBusy(false);
  };

  const add = (paths: string[]) =>
    run(async () => {
      try {
        for (const p of paths) await commands.repoAdd(p);
      } finally {
        await onAdded(); // también los que entraron antes de un fallo
      }
      onClose();
    });

  const search = () => run(async () => setFound(await commands.repoScan(path.trim())));
  const choosing = !!found?.length;

  return (
    <Dialog title={scan ? t.repoScan : t.repoAdd} onClose={onClose}>
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!scan) add([path.trim()]);
          else if (choosing) add(picked);
          else search();
        }}
      >
        <label>
          {scan ? t.repoScanPlaceholder : t.repoAddPlaceholder}
          <input
            autoFocus
            value={path}
            spellCheck={false}
            onChange={(e) => {
              setPath(e.target.value);
              setFound(null);
              setPicked([]);
            }}
          />
        </label>
        {found?.length === 0 && <p className="hint">{t.repoScanNone}</p>}
        {found?.map((p) => (
          <label key={p} className="inline wrap-any">
            <input
              type="checkbox"
              checked={picked.includes(p)}
              onChange={() => setPicked((x) => (x.includes(p) ? x.filter((y) => y !== p) : [...x, p]))}
            />
            {p}
          </label>
        ))}
        {error && (
          <p role="alert" className="error">
            {error}
          </p>
        )}
        <div className="actions">
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            {t.cancel}
          </button>
          <button
            type="submit"
            className="btn primary"
            disabled={busy || !path.trim() || (choosing && picked.length === 0)}
          >
            {!scan ? t.save : choosing ? t.repoAddPicked : t.repoScanRun}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

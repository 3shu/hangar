import { useCallback, useEffect, useState } from "react";
import {
  commands,
  type AppError,
  type EffectiveConfig_Serialize,
  type Environment,
  type Key,
  type Server_Serialize,
} from "../../bindings";
import { t } from "../../i18n";
import { emptyForm, fromServer, toInput, type Form } from "./form";
import { KeyPanel } from "./KeyPanel";

const ENVS: Environment[] = ["development", "staging", "production"];

const message = (e: unknown) => (e as Partial<AppError>)?.message ?? String(e);

function describe(s: Server_Serialize): string {
  const tg = s.target;
  if (tg.kind === "alias") return tg.alias;
  return `${tg.user ? `${tg.user}@` : ""}${tg.host}${tg.port ? `:${tg.port}` : ""}`;
}

export function EnvBadge({ env }: { env: Environment }) {
  return <span className={`env-badge ${env}`}>{t.serverEnv[env]}</span>;
}

export function ServerPanel() {
  const [servers, setServers] = useState<Server_Serialize[]>([]);
  const [keys, setKeys] = useState<Key[]>([]);
  // `id: null` = alta nueva.
  const [editing, setEditing] = useState<{ id: number | null; form: Form } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [effective, setEffective] = useState<EffectiveConfig_Serialize | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Alias de ~/.ssh/config sin importar y los marcados.
  const [importing, setImporting] = useState<{ aliases: string[]; picked: string[] } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setServers(await commands.serverList());
      setKeys(await commands.keyList());
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const open = (id: number | null, form: Form) => {
    setEditing({ id, form });
    setConfirmDelete(false);
    setEffective(null);
    setNotice(null);
  };

  const set = (patch: Partial<Form>) => setEditing((e) => e && { ...e, form: { ...e.form, ...patch } });

  const save = async () => {
    if (!editing) return;
    const input = toInput(editing.form);
    if (!input) return setNotice(t.serverBadPort);
    try {
      const s =
        editing.id === null
          ? await commands.serverCreate(input)
          : await commands.serverUpdate(editing.id, input);
      await refresh();
      open(s.id, fromServer(s));
      setNotice(t.serverSaved);
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const remove = async () => {
    if (editing?.id == null) return;
    try {
      await commands.serverDelete(editing.id);
      setEditing(null);
      setNotice(null);
      await refresh();
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const showEffective = async () => {
    if (editing?.id == null) return;
    try {
      setEffective(await commands.serverEffectiveConfig(editing.id));
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const startImport = async () => {
    setEditing(null);
    setNotice(null);
    try {
      const aliases = await commands.serverSshAliases();
      setImporting({ aliases, picked: aliases });
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const toggle = (a: string) =>
    setImporting(
      (i) => i && { ...i, picked: i.picked.includes(a) ? i.picked.filter((x) => x !== a) : [...i.picked, a] },
    );

  const doImport = async () => {
    if (!importing) return;
    // Uno a uno: un alias que falla (nombre repetido, inválido) no frena al resto.
    const failed: string[] = [];
    for (const alias of importing.picked) {
      await commands
        .serverCreate(toInput({ ...emptyForm, name: alias, alias })!)
        .catch((e) => failed.push(`${alias}: ${message(e)}`));
    }
    setImporting(null);
    await refresh();
    setNotice(
      failed.length ? t.error(failed.join("; ")) : t.serverImported(importing.picked.length),
    );
  };

  const f = editing?.form;
  return (
    <aside className="servers">
      <header>
        <span>{t.servers}</span>
        <span>
          <button onClick={startImport} title={t.serverImport} aria-label={t.serverImport}>
            ⤓
          </button>
          <button
            onClick={() => {
              setImporting(null);
              open(null, emptyForm);
            }}
            title={t.serverAdd}
            aria-label={t.serverAdd}
          >
            +
          </button>
        </span>
      </header>
      <ul>
        {servers.length === 0 && <li className="empty">{t.serverNone}</li>}
        {servers.map((s) => (
          <li key={s.id}>
            <button
              className={editing?.id === s.id ? "selected" : ""}
              onClick={() => open(s.id, fromServer(s))}
              title={describe(s)}
            >
              <span className="server-name">
                {s.favorite && "★ "}
                {s.name}
              </span>
              <EnvBadge env={s.environment} />
            </button>
          </li>
        ))}
      </ul>

      {importing && (
        <div className="server-form">
          {importing.aliases.length === 0 ? (
            <p className="notice">{t.serverImportNone}</p>
          ) : (
            importing.aliases.map((a) => (
              <label key={a} className="inline">
                <input type="checkbox" checked={importing.picked.includes(a)} onChange={() => toggle(a)} /> {a}
              </label>
            ))
          )}
          <div className="row">
            {importing.aliases.length > 0 && (
              <button onClick={doImport} disabled={importing.picked.length === 0}>
                {t.serverImportDo(importing.picked.length)}
              </button>
            )}
            <button onClick={() => setImporting(null)}>{t.cancel}</button>
          </div>
        </div>
      )}

      {f && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label>
            {t.serverName}
            <input value={f.name} onChange={(e) => set({ name: e.target.value })} required maxLength={64} />
          </label>
          <fieldset>
            <label>
              <input type="radio" checked={f.mode === "alias"} onChange={() => set({ mode: "alias" })} />{" "}
              {t.serverModeAlias}
            </label>
            <label>
              <input type="radio" checked={f.mode === "host"} onChange={() => set({ mode: "host" })} />{" "}
              {t.serverModeHost}
            </label>
          </fieldset>
          {f.mode === "alias" ? (
            <label>
              {t.serverAlias}
              <input value={f.alias} onChange={(e) => set({ alias: e.target.value })} required />
            </label>
          ) : (
            <>
              <label>
                {t.serverHost}
                <input value={f.host} onChange={(e) => set({ host: e.target.value })} required />
              </label>
              <div className="row">
                <label>
                  {t.serverUser}
                  <input value={f.user} onChange={(e) => set({ user: e.target.value })} />
                </label>
                <label className="port">
                  {t.serverPort}
                  <input
                    value={f.port}
                    onChange={(e) => set({ port: e.target.value })}
                    placeholder="22"
                    inputMode="numeric"
                  />
                </label>
              </div>
            </>
          )}
          <label>
            {t.serverKey}
            <select value={f.keyId} onChange={(e) => set({ keyId: e.target.value })}>
              <option value="">{t.serverKeyNone}</option>
              {keys.map((k) => (
                <option key={k.id} value={k.id}>
                  {k.name}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t.serverEnvironment}
            <select value={f.environment} onChange={(e) => set({ environment: e.target.value as Environment })}>
              {ENVS.map((env) => (
                <option key={env} value={env}>
                  {t.serverEnv[env]}
                </option>
              ))}
            </select>
          </label>
          <label className="inline">
            <input type="checkbox" checked={f.favorite} onChange={(e) => set({ favorite: e.target.checked })} />{" "}
            {t.serverFavorite}
          </label>
          <label>
            {t.serverNotes}
            <textarea value={f.notes} onChange={(e) => set({ notes: e.target.value })} rows={3} maxLength={4000} />
          </label>
          <div className="row">
            <button type="submit">{t.save}</button>
            <button type="button" onClick={() => setEditing(null)}>
              {t.cancel}
            </button>
          </div>
          {editing.id !== null && (
            <div className="row">
              <button type="button" onClick={showEffective}>
                {t.serverEffective}
              </button>
              {confirmDelete ? (
                <>
                  <button type="button" className="danger" onClick={remove}>
                    {t.serverDeleteConfirm}
                  </button>
                  <button type="button" onClick={() => setConfirmDelete(false)}>
                    {t.cancel}
                  </button>
                </>
              ) : (
                <button type="button" onClick={() => setConfirmDelete(true)}>
                  {t.serverDelete}
                </button>
              )}
            </div>
          )}
          {confirmDelete && <p className="notice">{t.serverDeleteHint}</p>}
          {effective && (
            <dl className="effective">
              <dt>{t.serverHost}</dt>
              <dd>{effective.hostname}</dd>
              <dt>{t.serverUser}</dt>
              <dd>{effective.user}</dd>
              <dt>{t.serverPort}</dt>
              <dd>{effective.port}</dd>
              {effective.proxyJump && (
                <>
                  <dt>ProxyJump</dt>
                  <dd>{effective.proxyJump}</dd>
                </>
              )}
              {effective.identityFiles.length > 0 && (
                <>
                  <dt>IdentityFile</dt>
                  {effective.identityFiles.map((p) => (
                    <dd key={p}>{p}</dd>
                  ))}
                </>
              )}
            </dl>
          )}
        </form>
      )}
      {notice && <p className="notice">{notice}</p>}
      <KeyPanel keys={keys} onChange={refresh} />
    </aside>
  );
}

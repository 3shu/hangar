import { useCallback, useEffect, useState } from "react";
import { requestSsh } from "../terminal/openSsh";
import {
  commands,
  events,
  type EffectiveConfig_Serialize,
  type Environment,
  type Key,
  type ReachResult_Serialize,
  type Server_Serialize,
  type VpnStatus_Serialize,
} from "../../bindings";
import { errorText, t } from "../../i18n";
import { emptyForm, fromServer, toInput, type Form } from "./form";
import { KeyForm } from "./KeyForm";
import { KeyPanel } from "./KeyPanel";
import { TransferSection } from "../transfers/TransferSection";
import { TunnelSection } from "../tunnels/TunnelSection";
import { DATA_CHANGED } from "../config/ConfigSection";
import { vpnPolicy } from "../vpn/policy";

/** Opción del selector que abre el alta de llave; no es un id. */
const NEW_KEY = "new";

const ENVS: Environment[] = ["development", "staging", "production"];

/** Espera a que la VPN quede apagada tras pedir la desconexión (máx. 15 s). */
function disconnectAndWait(): Promise<void> {
  return new Promise((resolve, reject) => {
    const off = events.vpnStatus.listen(({ payload }) => {
      if (payload.state === "disconnected" || payload.state === "error") done(resolve);
    });
    const timer = setTimeout(() => done(() => reject(new Error("timeout"))), 15000);
    const done = (f: () => void) => {
      clearTimeout(timer);
      off.then((u) => u());
      f();
    };
    // Tras registrar el listener: así no se pierde el evento.
    off.then(() => commands.vpnDisconnect());
  });
}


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
  const [vpnProfiles, setVpnProfiles] = useState<string[]>([]);
  const [vpn, setVpn] = useState<VpnStatus_Serialize>({ state: "disconnected", profile: null, detail: null });
  // Atado al id: una comprobación lenta de A no debe mostrarse bajo B.
  const [reachOf, setReachOf] = useState<{ id: number; r: ReachResult_Serialize | "checking" } | null>(null);
  const [switching, setSwitching] = useState(false);
  // `id: null` = alta nueva.
  const [editing, setEditing] = useState<{ id: number | null; form: Form } | null>(null);
  const [addingKey, setAddingKey] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [effective, setEffective] = useState<EffectiveConfig_Serialize | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Alias de ~/.ssh/config sin importar y los marcados.
  const [importing, setImporting] = useState<{ aliases: string[]; picked: string[] } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setServers(await commands.serverList());
      setKeys(await commands.keyList());
      setVpnProfiles(await commands.vpnProfiles());
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    return () => window.removeEventListener(DATA_CHANGED, refresh);
  }, [refresh]);

  useEffect(() => {
    commands.vpnStatus().then(setVpn);
    const off = events.vpnStatus.listen(({ payload }) => setVpn(payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  const open = (id: number | null, form: Form) => {
    setEditing({ id, form });
    setAddingKey(false);
    setConfirmDelete(false);
    setEffective(null);
    setNotice(null);
    // Perfiles importados desde la barra de VPN después de abrir el panel.
    commands.vpnProfiles().then(setVpnProfiles);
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
      setNotice(t.error(errorText(e)));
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
      setNotice(t.error(errorText(e)));
    }
  };

  const showEffective = async () => {
    if (editing?.id == null) return;
    try {
      setEffective(await commands.serverEffectiveConfig(editing.id));
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const check = async () => {
    const id = editing?.id;
    if (id == null) return;
    setReachOf({ id, r: "checking" });
    try {
      const r = await commands.serverCheck(id);
      setReachOf((cur) => (cur?.id === id ? { id, r } : cur));
    } catch (e) {
      setReachOf((cur) => (cur?.id === id ? null : cur));
      setNotice(t.error(errorText(e)));
    }
  };

  // Solo con el clic del usuario (spec 7.3): apaga la activa y conecta la requerida
  // con las credenciales de Keychain.
  const switchVpn = async (required: string, active: string | null) => {
    setSwitching(true);
    setNotice(null);
    try {
      if (active) await disconnectAndWait();
      await commands.vpnConnect(required, null, null, null, false);
    } catch (e) {
      setNotice(t.serverVpnSwitchFailed(errorText(e)));
    }
    setSwitching(false);
  };

  const startImport = async () => {
    setEditing(null);
    setNotice(null);
    try {
      const aliases = await commands.serverSshAliases();
      setImporting({ aliases, picked: aliases });
    } catch (e) {
      setNotice(t.error(errorText(e)));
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
        .catch((e) => failed.push(`${alias}: ${errorText(e)}`));
    }
    setImporting(null);
    await refresh();
    setNotice(
      failed.length ? t.error(failed.join("; ")) : t.serverImported(importing.picked.length),
    );
  };

  // Política con lo guardado, no con el formulario a medio editar.
  const saved = servers.find((s) => s.id === editing?.id);
  const vpnNotice = () => {
    const p = vpnPolicy(saved?.vpnProfile ?? null, vpn, vpnProfiles);
    switch (p.kind) {
      case "none":
        return null;
      case "ok":
        return <p className="notice">{t.serverVpnOk(saved?.vpnProfile ?? "")}</p>;
      case "pending":
        return <p className="notice">{t.serverVpnPending}</p>;
      case "missing":
        return <p className="notice warn">{t.serverVpnMissing(p.required)}</p>;
      case "switch":
        return (
          <div className="notice warn">
            {t.serverVpnNeeded(p.required, p.active)}{" "}
            <button type="button" disabled={switching} onClick={() => switchVpn(p.required, p.active)}>
              {t.serverVpnSwitch(p.required)}
            </button>
          </div>
        );
    }
  };

  const reach = reachOf && reachOf.id === editing?.id ? reachOf.r : null;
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
            <select
              value={addingKey ? NEW_KEY : f.keyId}
              onChange={(e) => {
                const v = e.target.value;
                setAddingKey(v === NEW_KEY);
                if (v !== NEW_KEY) set({ keyId: v });
              }}
            >
              <option value="">{t.serverKeyNone}</option>
              {keys.map((k) => (
                <option key={k.id} value={k.id}>
                  {k.name}
                </option>
              ))}
              <option value={NEW_KEY}>{t.serverKeyNew}</option>
            </select>
          </label>
          {addingKey && (
            <KeyForm
              onDone={async (k) => {
                await refresh();
                setAddingKey(false);
                // Solo en el servidor donde se pidió, por si se abrió otro entretanto.
                setEditing((e) =>
                  e && e.id === editing.id ? { ...e, form: { ...e.form, keyId: k.id.toString() } } : e,
                );
              }}
              onCancel={() => setAddingKey(false)}
            />
          )}
          <label>
            {t.serverVpn}
            <select value={f.vpnProfile} onChange={(e) => set({ vpnProfile: e.target.value })}>
              <option value="">{t.serverVpnNone}</option>
              {[...new Set([...vpnProfiles, f.vpnProfile].filter(Boolean))].map((p) => (
                <option key={p} value={p}>
                  {p}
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
            {/* Con el alta de llave abierta, guardar dejaría el servidor sin ella. */}
            <button type="submit" disabled={addingKey}>
              {t.save}
            </button>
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
          {editing.id !== null && vpnNotice()}
          {editing.id !== null && (
            <button type="button" onClick={check} disabled={reach === "checking"}>
              {reach === "checking" ? t.serverChecking : t.serverCheck}
            </button>
          )}
          {saved && (
            <button type="button" onClick={() => requestSsh({ id: saved.id, name: saved.name, env: saved.environment })}>
              {t.serverOpenTerminal}
            </button>
          )}
          {reach && reach !== "checking" && (
            <p className={`reach ${reach.reach}`}>
              {t.reach[reach.reach]} · {reach.elapsedMs} ms
              {reach.reach !== "ok" && reach.detail && <small>{reach.detail}</small>}
              {saved && reach.reach === "hostKeyUnknown" && (
                <button type="button" className="primary" onClick={() => requestSsh({ id: saved.id, name: saved.name, env: saved.environment })}>
                  {t.serverOpenTerminalHostKey}
                </button>
              )}
            </p>
          )}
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
      {editing?.id != null && <TunnelSection serverId={editing.id} />}
      {editing?.id != null && <TransferSection serverId={editing.id} />}
      {notice && <p className="notice">{notice}</p>}
      <KeyPanel keys={keys} onChange={refresh} />
    </aside>
  );
}

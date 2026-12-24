import { useState } from "react";
import { commands, type Environment, type Key, type Server_Serialize } from "../../bindings";
import { errorText, t } from "../../i18n";
import { Dialog } from "../shell/Dialog";
import { profileLabel } from "../vpn/policy";
import { emptyForm, fromServer, toInput, type Form } from "./form";
import { KeyForm } from "./KeyForm";

/** Opción del selector que abre el alta de llave; no es un id. */
const NEW_KEY = "new";

const ENVS: Environment[] = ["development", "staging", "production"];

interface Props {
  /** `null` = alta nueva. */
  server: Server_Serialize | null;
  keys: Key[];
  profiles: string[];
  onSaved: (s: Server_Serialize) => void;
  onDeleted: () => void;
  /** Hay una llave nueva en el inventario. */
  onKeyAdded: () => Promise<void>;
  onClose: () => void;
}

/** Crear o editar un servidor. */
export function ServerDialog({ server, keys, profiles, onSaved, onDeleted, onKeyAdded, onClose }: Props) {
  const [f, setForm] = useState<Form>(server ? fromServer(server) : emptyForm);
  const [addingKey, setAddingKey] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const set = (patch: Partial<Form>) => setForm((x) => ({ ...x, ...patch }));

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setNotice(null);
    try {
      await action();
    } catch (e) {
      setNotice(t.error(errorText(e)));
      setBusy(false);
    }
  };

  const save = () => {
    const input = toInput(f);
    if (!input) return setNotice(t.serverBadPort);
    run(async () => onSaved(server ? await commands.serverUpdate(server.id, input) : await commands.serverCreate(input)));
  };

  return (
    <Dialog title={server ? t.serverEdit(server.name) : t.serverAdd} onClose={onClose}>
      <form
        className="form"
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <div className="row">
          <label>
            {t.serverName}
            <input value={f.name} onChange={(e) => set({ name: e.target.value })} required maxLength={64} />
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
        </div>
        <fieldset>
          <legend>{t.serverConnectUsing}</legend>
          <label className="inline">
            <input type="radio" name="mode" checked={f.mode === "alias"} onChange={() => set({ mode: "alias" })} />
            {t.serverModeAlias}
          </label>
          <label className="inline">
            <input type="radio" name="mode" checked={f.mode === "host"} onChange={() => set({ mode: "host" })} />
            {t.serverModeHost}
          </label>
        </fieldset>
        {f.mode === "alias" ? (
          <label>
            {t.serverAlias}
            <input value={f.alias} onChange={(e) => set({ alias: e.target.value })} required spellCheck={false} />
          </label>
        ) : (
          <div className="row">
            <label>
              {t.serverHost}
              <input value={f.host} onChange={(e) => set({ host: e.target.value })} required spellCheck={false} />
            </label>
            <label className="w-user">
              {t.serverUser}
              <input value={f.user} onChange={(e) => set({ user: e.target.value })} spellCheck={false} />
            </label>
            <label className="w-port">
              {t.serverPort}
              <input
                value={f.port}
                onChange={(e) => set({ port: e.target.value })}
                placeholder="22"
                inputMode="numeric"
              />
            </label>
          </div>
        )}
        <div className="row">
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
          <label>
            {t.serverVpn}
            <select value={f.vpnProfile} onChange={(e) => set({ vpnProfile: e.target.value })}>
              <option value="">{t.serverVpnNone}</option>
              {[...new Set([...profiles, f.vpnProfile].filter(Boolean))].map((p) => (
                <option key={p} value={p}>
                  {profileLabel(p)}
                </option>
              ))}
            </select>
          </label>
        </div>
        {addingKey && (
          <div className="subform">
            <KeyForm
              onDone={async (k) => {
                await onKeyAdded();
                setAddingKey(false);
                set({ keyId: k.id.toString() });
              }}
              onCancel={() => setAddingKey(false)}
            />
          </div>
        )}
        <label>
          {t.serverNotes}
          <textarea value={f.notes} onChange={(e) => set({ notes: e.target.value })} rows={3} maxLength={4000} />
        </label>
        <label className="inline">
          <input type="checkbox" checked={f.favorite} onChange={(e) => set({ favorite: e.target.checked })} />
          {t.serverFavorite}
        </label>
        {confirmDelete && <p className="hint">{t.serverDeleteHint}</p>}
        {notice && (
          <p role="alert" className="error">
            {notice}
          </p>
        )}
        <div className="actions">
          {server &&
            (confirmDelete ? (
              <button
                type="button"
                className="btn danger"
                disabled={busy}
                onClick={() =>
                  run(async () => {
                    await commands.serverDelete(server.id);
                    onDeleted();
                  })
                }
              >
                {t.serverDeleteConfirm}
              </button>
            ) : (
              <button type="button" className="btn danger" onClick={() => setConfirmDelete(true)}>
                {t.serverDelete}
              </button>
            ))}
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            {t.cancel}
          </button>
          {/* Con el alta de llave abierta, guardar dejaría el servidor sin ella. */}
          <button type="submit" className="btn primary" disabled={addingKey || busy}>
            {t.save}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

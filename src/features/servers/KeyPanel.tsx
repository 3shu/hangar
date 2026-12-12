import { useState } from "react";
import { commands, type AppError, type Key, type KeyCheck } from "../../bindings";
import { t } from "../../i18n";

const message = (e: unknown) => (e as Partial<AppError>)?.message ?? String(e);

/** Inventario de llaves (spec 7.6). Nunca muestra ni lee el contenido. */
export function KeyPanel({ keys, onChange }: { keys: Key[]; onChange: () => Promise<void> }) {
  const [adding, setAdding] = useState<{ path: string; name: string; import: boolean } | null>(null);
  // Mensaje de NeedsConfirmation: permisos amplios en una referencia.
  const [confirmPerms, setConfirmPerms] = useState<string | null>(null);
  const [selected, setSelected] = useState<{ key: Key; check: KeyCheck | null } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const register = async (fixPerms: boolean) => {
    if (!adding) return;
    setConfirmPerms(null);
    try {
      await commands.keyRegister(adding.path.trim(), adding.name, adding.import, fixPerms);
      setAdding(null);
      setNotice(t.keyRegistered);
      await onChange();
    } catch (e) {
      const err = e as Partial<AppError>;
      if (err.kind === "NeedsConfirmation") setConfirmPerms(err.message ?? "");
      else setNotice(t.error(message(e)));
    }
  };

  const select = async (key: Key) => {
    setAdding(null);
    setConfirmDelete(false);
    setNotice(null);
    setSelected({ key, check: null });
    try {
      const check = await commands.keyCheck(key.id);
      setSelected((s) => (s?.key.id === key.id ? { key, check } : s));
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const remove = async () => {
    if (!selected) return;
    try {
      await commands.keyDelete(selected.key.id);
      setSelected(null);
      setConfirmDelete(false);
      await onChange();
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const c = selected?.check;
  return (
    <section className="keys">
      <header>
        <span>{t.keys}</span>
        <button
          onClick={() => {
            setSelected(null);
            setNotice(null);
            setConfirmPerms(null);
            setAdding({ path: "", name: "", import: false });
          }}
          title={t.keyAdd}
          aria-label={t.keyAdd}
        >
          +
        </button>
      </header>
      <ul>
        {keys.length === 0 && <li className="empty">{t.keyNone}</li>}
        {keys.map((k) => (
          <li key={k.id}>
            <button className={selected?.key.id === k.id ? "selected" : ""} onClick={() => select(k)} title={k.path}>
              <span className="server-name">{k.name}</span>
              <small>{k.imported ? t.keyImported : t.keyReference}</small>
            </button>
          </li>
        ))}
      </ul>

      {adding && (
        <form
          className="server-form"
          onSubmit={(e) => {
            e.preventDefault();
            register(false);
          }}
        >
          <label>
            {t.keyPath}
            <input
              value={adding.path}
              onChange={(e) => {
                setConfirmPerms(null); // la confirmación era para la ruta anterior
                setAdding({ ...adding, path: e.target.value });
              }}
              placeholder="/Users/…/.ssh/aws.pem"
              required
            />
          </label>
          <label>
            {t.keyName}
            <input
              value={adding.name}
              onChange={(e) => setAdding({ ...adding, name: e.target.value })}
              required
              maxLength={64}
            />
          </label>
          <label className="inline">
            <input
              type="checkbox"
              checked={adding.import}
              onChange={(e) => {
                setConfirmPerms(null);
                setAdding({ ...adding, import: e.target.checked });
              }}
            />{" "}
            {t.keyImport}
          </label>
          {confirmPerms !== null && (
            <>
              <p className="notice">{confirmPerms}</p>
              <button type="button" className="danger" onClick={() => register(true)}>
                {t.keyFixPerms}
              </button>
            </>
          )}
          <div className="row">
            <button type="submit">{t.save}</button>
            <button type="button" onClick={() => setAdding(null)}>
              {t.cancel}
            </button>
          </div>
        </form>
      )}

      {selected && (
        <div className="server-form">
          <code>{selected.key.path}</code>
          {c && (
            <ul className="key-check">
              <li>{t.keyStatus[c.status]}</li>
              <li>
                {t.keyMode(c.mode.toString(8).padStart(4, "0"))}
                {!c.permsOk && c.status !== "missing" && ` — ${t.keyPermsBad}`}
              </li>
              {c.syncedFolder && <li>{t.keySynced}</li>}
            </ul>
          )}
          <div className="row">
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
          {confirmDelete && (
            <p className="notice">{selected.key.imported ? t.keyDeleteCopy : t.keyDeleteRef}</p>
          )}
        </div>
      )}
      {notice && <p className="notice">{notice}</p>}
    </section>
  );
}

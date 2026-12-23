import { useState } from "react";
import { commands, type Key, type KeyCheck } from "../../bindings";
import { errorText, t } from "../../i18n";
import { KeyForm } from "./KeyForm";

/** Inventario de llaves (spec 7.6). Nunca muestra ni lee el contenido. */
export function KeyPanel({ keys, onChange }: { keys: Key[]; onChange: () => Promise<void> }) {
  const [adding, setAdding] = useState(false);
  const [selected, setSelected] = useState<{ key: Key; check: KeyCheck | null } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  const select = async (key: Key) => {
    setAdding(false);
    setConfirmDelete(false);
    setNotice(null);
    setSelected({ key, check: null });
    try {
      const check = await commands.keyCheck(key.id);
      setSelected((s) => (s?.key.id === key.id ? { key, check } : s));
    } catch (e) {
      setNotice(t.error(errorText(e)));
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
      setNotice(t.error(errorText(e)));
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
            setAdding(true);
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
        <KeyForm
          onDone={() => {
            setAdding(false);
            setNotice(t.keyRegistered);
            onChange();
          }}
          onCancel={() => setAdding(false)}
        />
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

import { useState } from "react";
import { commands, type Key, type KeyCheck } from "../../bindings";
import { errorText, t } from "../../i18n";
import { Dialog } from "../shell/Dialog";
import { Status } from "../shell/icons";
import { PickList, SplitView } from "../shell/SplitView";
import { KeyForm } from "./KeyForm";

/** Inventario de llaves (spec 7.6). Nunca muestra ni lee el contenido. */
export function KeyView({ keys, onChange }: { keys: Key[]; onChange: () => Promise<void> }) {
  const [adding, setAdding] = useState(false);
  const [selected, setSelected] = useState<number | null>(null);
  // Atado al id: una comprobación lenta de A no debe mostrarse bajo B.
  const [check, setCheck] = useState<{ id: number; c: KeyCheck } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const select = async (id: number) => {
    setSelected(id);
    setConfirmDelete(false);
    setError(null);
    try {
      setCheck({ id, c: await commands.keyCheck(id) });
    } catch (e) {
      setError(t.error(errorText(e)));
    }
  };

  const remove = async (id: number) => {
    try {
      await commands.keyDelete(id);
      setSelected(null);
      await onChange();
    } catch (e) {
      setError(t.error(errorText(e)));
    }
    setConfirmDelete(false);
  };

  const key = keys.find((k) => k.id === selected);
  const c = check && check.id === selected ? check.c : null;
  const badPerms = !!c && !c.permsOk && c.status !== "missing";
  return (
    <SplitView
      title={t.keys}
      actions={
        <button type="button" className="btn primary" onClick={() => setAdding(true)}>
          {t.keyAdd}
        </button>
      }
      list={
        <PickList
          items={keys.map((k) => ({ ...k, note: k.imported ? t.keyImported : t.keyReference }))}
          selected={selected}
          empty={t.keyNone}
          onSelect={select}
        />
      }
    >
      {key ? (
        <>
          <h2>{key.name}</h2>
          <p className="mono hint wrap-any">{key.path}</p>
          {c && (
            <ul className="checks">
              <li className={c.status === "ok" || c.status === "unchecked" ? "state" : "state error-text"}>
                <Status tone={c.status === "ok" ? "on" : c.status === "unchecked" ? "off" : "error"} />
                {t.keyStatus[c.status]}
              </li>
              {c.status !== "missing" && (
                <li className={badPerms ? "state error-text" : "state"}>
                  <Status tone={badPerms ? "error" : "on"} />
                  {t.keyMode(c.mode.toString(8).padStart(4, "0"))}
                  {badPerms && `. ${t.keyPermsBad}`}
                </li>
              )}
              {c.syncedFolder && (
                <li className="state error-text">
                  <Status tone="error" />
                  {t.keySynced}
                </li>
              )}
            </ul>
          )}
          <p className="hint">{key.imported ? t.keyDeleteCopy : t.keyDeleteRef}</p>
          <div className="actions">
            {confirmDelete ? (
              <>
                <button type="button" className="btn danger" onClick={() => remove(key.id)}>
                  {t.serverDeleteConfirm}
                </button>
                <button type="button" className="btn" onClick={() => setConfirmDelete(false)}>
                  {t.cancel}
                </button>
              </>
            ) : (
              <button type="button" className="btn danger" onClick={() => setConfirmDelete(true)}>
                {t.serverDelete}
              </button>
            )}
          </div>
        </>
      ) : (
        keys.length > 0 && <p className="hint">{t.keyPick}</p>
      )}
      {error && (
        <p role="alert" className="error">
          {error}
        </p>
      )}
      {adding && (
        <Dialog title={t.keyAdd} onClose={() => setAdding(false)}>
          <KeyForm
            onDone={async (k) => {
              setAdding(false);
              await onChange();
              select(k.id);
            }}
            onCancel={() => setAdding(false)}
          />
        </Dialog>
      )}
    </SplitView>
  );
}

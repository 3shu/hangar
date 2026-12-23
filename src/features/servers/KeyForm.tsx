import { useState, type KeyboardEvent } from "react";
import { commands, type AppError, type Key } from "../../bindings";
import { errorText, t } from "../../i18n";

/**
 * Alta de una llave por su ruta (spec 7.6). Es un `div` y no un `form` porque
 * también se usa dentro del formulario de servidor, y HTML no permite anidarlos.
 */
export function KeyForm({ onDone, onCancel }: { onDone: (key: Key) => void; onCancel: () => void }) {
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [copy, setCopy] = useState(false);
  const [busy, setBusy] = useState(false);
  // Mensaje de NeedsConfirmation: permisos amplios en una referencia.
  const [confirmPerms, setConfirmPerms] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const ready = !busy && path.trim() !== "" && name.trim() !== "";

  const register = async (fixPerms: boolean) => {
    if (!ready) return;
    setBusy(true);
    setConfirmPerms(null);
    setError(null);
    try {
      onDone(await commands.keyRegister(path.trim(), name, copy, fixPerms));
    } catch (e) {
      if ((e as Partial<AppError>).kind === "NeedsConfirmation") setConfirmPerms(errorText(e));
      else setError(t.error(errorText(e)));
    }
    setBusy(false);
  };

  // Intro registra la llave, no envía el formulario de servidor que la contiene.
  const onEnter = (e: KeyboardEvent) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    register(false);
  };

  return (
    <div className="form">
      <label>
        {t.keyPath}
        <input
          value={path}
          onChange={(e) => {
            setConfirmPerms(null); // la confirmación era para la ruta anterior
            setPath(e.target.value);
          }}
          onKeyDown={onEnter}
          placeholder="~/.ssh/aws.pem"
          disabled={busy}
          autoFocus
        />
      </label>
      <label>
        {t.keyName}
        <input
          value={name}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={onEnter}
          disabled={busy}
          maxLength={64}
        />
      </label>
      <label className="inline">
        <input
          type="checkbox"
          checked={copy}
          disabled={busy}
          onChange={(e) => {
            setConfirmPerms(null);
            setCopy(e.target.checked);
          }}
        />
        {t.keyImport}
      </label>
      {confirmPerms !== null && (
        <>
          <p className="hint">{confirmPerms}</p>
          <button type="button" className="btn danger" disabled={!ready} onClick={() => register(true)}>
            {t.keyFixPerms}
          </button>
        </>
      )}
      {error && (
        <p role="alert" className="error">
          {error}
        </p>
      )}
      <div className="actions">
        <button type="button" className="btn" disabled={!ready} onClick={() => register(false)}>
          {t.keyAdd}
        </button>
        <button type="button" className="btn" disabled={busy} onClick={onCancel}>
          {t.cancel}
        </button>
      </div>
    </div>
  );
}

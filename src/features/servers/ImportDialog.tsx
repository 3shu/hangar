import { useEffect, useState } from "react";
import { commands } from "../../bindings";
import { errorText, t } from "../../i18n";
import { Dialog } from "../shell/Dialog";
import { emptyForm, toInput } from "./form";

/** Importa alias de `~/.ssh/config` como servidores. El archivo solo se lee. */
export function ImportDialog({ onDone, onClose }: { onDone: () => Promise<void>; onClose: () => void }) {
  const [aliases, setAliases] = useState<string[] | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    commands.serverSshAliases().then(
      (list) => {
        setAliases(list);
        setPicked(list);
      },
      (e) => setNotice(t.error(errorText(e))),
    );
  }, []);

  const toggle = (a: string) => setPicked((p) => (p.includes(a) ? p.filter((x) => x !== a) : [...p, a]));

  const doImport = async () => {
    setBusy(true);
    // Uno a uno: un alias que falla (nombre repetido, inválido) no frena al resto.
    const failed: string[] = [];
    const done: string[] = [];
    for (const alias of picked) {
      await commands.serverCreate(toInput({ ...emptyForm, name: alias, alias })!).then(
        () => done.push(alias),
        (e) => failed.push(`${alias}: ${errorText(e)}`),
      );
    }
    await onDone();
    if (failed.length === 0) return onClose();
    setAliases((list) => list && list.filter((a) => !done.includes(a)));
    setPicked((p) => p.filter((a) => !done.includes(a)));
    setNotice(t.error(failed.join("; ")));
    setBusy(false);
  };

  return (
    <Dialog title={t.serverImport} onClose={onClose}>
      <div className="form">
        {aliases?.length === 0 && <p className="hint">{t.serverImportNone}</p>}
        {aliases?.map((a) => (
          <label key={a} className="inline">
            <input type="checkbox" checked={picked.includes(a)} onChange={() => toggle(a)} />
            {a}
          </label>
        ))}
        {notice && (
          <p role="alert" className="error">
            {notice}
          </p>
        )}
        <div className="actions">
          <span className="spacer" />
          <button type="button" className="btn" onClick={onClose}>
            {t.cancel}
          </button>
          {!!aliases?.length && (
            <button type="button" className="btn primary" disabled={busy || picked.length === 0} onClick={doImport}>
              {t.serverImportDo(picked.length)}
            </button>
          )}
        </div>
      </div>
    </Dialog>
  );
}

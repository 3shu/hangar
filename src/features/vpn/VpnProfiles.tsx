import { useCallback, useEffect, useRef, useState } from "react";
import { commands, type AppError } from "../../bindings";
import { errorText, t } from "../../i18n";
import { Status } from "../shell/icons";
import { activeProfile, profileLabel } from "./policy";
import type { VpnData } from "./useVpn";

/** Ruta de un `.ovpn` soltado en la ventana. Objeto para distinguir soltar dos veces el mismo. */
export interface Drop {
  path: string;
}

interface Props {
  vpn: VpnData;
  pendingDrop: Drop | null;
  onDropHandled: () => void;
}

/** Perfiles VPN importados: importar, credenciales en Keychain y borrar. */
export function VpnProfiles({ vpn, pendingDrop, onDropHandled }: Props) {
  const { status, profiles, refresh } = vpn;
  const [path, setPath] = useState("");
  const [saved, setSaved] = useState<string[]>([]);
  const [notice, setNotice] = useState<{ text: string; error: boolean } | null>(null);
  // Perfil con scripts a la espera de confirmación explícita (spec R1).
  const [confirm, setConfirm] = useState<{ path: string; detail: string } | null>(null);
  // Archivo auth-user-pass del perfil recién importado, para migrarlo a Keychain.
  const [credsFile, setCredsFile] = useState<{ id: string; path: string } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const handled = useRef<Drop | null>(null);

  const fail = (e: unknown) => setNotice({ text: t.error(errorText(e)), error: true });

  const checkSaved = useCallback(async () => {
    const has = await Promise.all(profiles.map((p) => commands.vpnHasCredentials(p).catch(() => false)));
    setSaved(profiles.filter((_, i) => has[i]));
  }, [profiles]);

  useEffect(() => {
    checkSaved();
  }, [checkSaved, status.state]);

  const doImport = useCallback(
    async (p: string, allowScripts: boolean) => {
      setConfirm(null);
      setCredsFile(null);
      setNotice(null);
      try {
        const r = await commands.vpnImport(p, allowScripts);
        await refresh();
        setPath("");
        setNotice({ text: t.vpnImported, error: false });
        if (r.credentialsFile) setCredsFile({ id: r.id, path: r.credentialsFile });
      } catch (e) {
        if ((e as Partial<AppError>).kind === "NeedsConfirmation") setConfirm({ path: p, detail: errorText(e) });
        else fail(e);
      }
    },
    [refresh],
  );

  useEffect(() => {
    // StrictMode repite el efecto con el mismo valor: sin esto importaría dos veces.
    if (!pendingDrop || handled.current === pendingDrop) return;
    handled.current = pendingDrop;
    onDropHandled();
    doImport(pendingDrop.path, false);
  }, [pendingDrop, onDropHandled, doImport]);

  const act = async (f: () => Promise<unknown>, done?: string) => {
    setNotice(null);
    try {
      await f();
      if (done) setNotice({ text: done, error: false });
    } catch (e) {
      fail(e);
    }
    checkSaved();
  };

  const running = activeProfile(status);
  return (
    <section className="setting" aria-labelledby="vpn-profiles-title">
      <h2 id="vpn-profiles-title">{t.vpnProfiles}</h2>
      <ul className="rows">
        {profiles.length === 0 && <li className="hint">{t.vpnNoProfiles}</li>}
        {profiles.map((p) => (
          <li key={p}>
            <span className="name wide">
              <Status tone={p === running ? (status.state === "connected" ? "on" : "busy") : "off"} />
              <span className="ellipsis" title={p}>
                {profileLabel(p)}
              </span>
            </span>
            <span className="grow">
              {p === running && `${t.vpnState[status.state]}. `}
              {saved.includes(p) && t.vpnSaved}
            </span>
            <span className="actions">
              {deleting === p ? (
                <>
                  <button
                    type="button"
                    className="btn small danger"
                    onClick={() => {
                      setDeleting(null);
                      act(async () => {
                        await commands.vpnDelete(p);
                        await refresh();
                      });
                    }}
                  >
                    {t.vpnDeleteConfirm}
                  </button>
                  <button type="button" className="btn small" onClick={() => setDeleting(null)}>
                    {t.cancel}
                  </button>
                </>
              ) : (
                <>
                  {saved.includes(p) && (
                    <button
                      type="button"
                      className="btn small"
                      title={t.vpnForgetHint}
                      onClick={() => act(() => commands.vpnForgetCredentials(p))}
                    >
                      {t.vpnForget}
                    </button>
                  )}
                  {p !== running && (
                    <button type="button" className="btn small" title={t.vpnDelete} onClick={() => setDeleting(p)}>
                      {t.serverDelete}
                    </button>
                  )}
                </>
              )}
            </span>
          </li>
        ))}
      </ul>
      <form
        className="form inline-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (path.trim()) doImport(path.trim(), false);
        }}
      >
        <input
          aria-label={t.vpnImportPlaceholder}
          placeholder={t.vpnImportPlaceholder}
          value={path}
          spellCheck={false}
          onChange={(e) => {
            setConfirm(null); // la confirmación era para la ruta anterior
            setPath(e.target.value);
          }}
        />
        <button type="submit" className="btn" disabled={!path.trim()}>
          {t.vpnImport}
        </button>
      </form>
      {confirm && (
        <div role="alert" className="ask">
          <p>{confirm.detail}</p>
          <div className="actions">
            <button type="button" className="btn danger" onClick={() => doImport(confirm.path, true)}>
              {t.vpnImportAnyway}
            </button>
            <button type="button" className="btn" onClick={() => setConfirm(null)}>
              {t.cancel}
            </button>
          </div>
        </div>
      )}
      {credsFile && (
        <div className="ask">
          <p>{t.vpnCredentialsFile(credsFile.path)}</p>
          <div className="actions">
            <button
              type="button"
              className="btn"
              onClick={() =>
                act(async () => {
                  await commands.vpnSaveCredentialsFile(credsFile.id, credsFile.path);
                  setCredsFile(null);
                }, t.vpnCredentialsSaved(credsFile.path))
              }
            >
              {t.vpnSaveKeychain}
            </button>
          </div>
        </div>
      )}
      {(notice || vpn.error) && (
        <p role={notice?.error === false ? "status" : "alert"} className={notice?.error === false ? "hint" : "error"}>
          {notice?.text ?? t.error(vpn.error!)}
        </p>
      )}
    </section>
  );
}

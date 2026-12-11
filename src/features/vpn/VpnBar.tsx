import { useCallback, useEffect, useState } from "react";
import { commands, events, tauriEvents, type AppError, type VpnStatus } from "../../bindings";
import { t } from "../../i18n";

// `mi-vpn-1734000000000` → `mi-vpn`.
const label = (id: string) => id.replace(/-\d+$/, "");

function message(e: unknown): string {
  const err = e as Partial<AppError>;
  return err?.message ?? String(e);
}

export function VpnBar() {
  const [status, setStatus] = useState<VpnStatus | null>(null);
  const [profiles, setProfiles] = useState<string[]>([]);
  const [selected, setSelected] = useState("");
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [otp, setOtp] = useState("");
  const [remember, setRemember] = useState(false);
  const [path, setPath] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  // Perfil con scripts a la espera de confirmación explícita (spec R1).
  const [confirm, setConfirm] = useState<{ path: string; detail: string } | null>(null);
  // Archivo auth-user-pass del perfil recién importado, para migrarlo a Keychain.
  const [credsFile, setCredsFile] = useState<{ id: string; path: string } | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);
  // Hay credenciales en Keychain para el perfil elegido: no se piden usuario ni contraseña.
  const [saved, setSaved] = useState(false);

  const refresh = useCallback(async () => {
    const list = await commands.vpnProfiles();
    setProfiles(list);
    setSelected((s) => (list.includes(s) ? s : (list[0] ?? "")));
  }, []);

  useEffect(() => {
    refresh();
    commands.vpnStatus().then(setStatus);
    const off = events.vpnStatus.listen(({ payload }) => setStatus(payload));
    return () => {
      off.then((f) => f());
    };
  }, [refresh]);

  const doImport = useCallback(
    async (p: string, allowScripts: boolean) => {
      setConfirm(null);
      try {
        const r = await commands.vpnImport(p, allowScripts);
        await refresh();
        setSelected(r.id);
        setPath("");
        setNotice(t.vpnImported);
        setCredsFile(r.credentialsFile ? { id: r.id, path: r.credentialsFile } : null);
      } catch (e) {
        const err = e as Partial<AppError>;
        if (err.kind === "NeedsConfirmation") setConfirm({ path: p, detail: err.message ?? "" });
        else setNotice(t.error(message(e)));
      }
    },
    [refresh],
  );

  // Soltar un .ovpn sobre la ventana lo importa.
  useEffect(() => {
    const off = tauriEvents.dragDrop.listen(({ payload }) => {
      const p = payload.paths.find((x) => x.endsWith(".ovpn"));
      if (p) doImport(p, false);
    });
    return () => {
      off.then((f) => f());
    };
  }, [doImport]);

  const checkSaved = useCallback(async () => {
    setSaved(selected ? await commands.vpnHasCredentials(selected).catch(() => false) : false);
  }, [selected]);

  useEffect(() => {
    checkSaved();
  }, [checkSaved]);

  const state = status?.state ?? "disconnected";
  const idle = state === "disconnected" || state === "error";

  const saveCreds = async () => {
    if (!credsFile) return;
    try {
      await commands.vpnSaveCredentialsFile(credsFile.id, credsFile.path);
      setNotice(t.vpnCredentialsSaved(credsFile.path));
      setCredsFile(null);
      checkSaved();
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const remove = async () => {
    setConfirmDelete(false);
    try {
      await commands.vpnDelete(selected);
      await refresh();
    } catch (e) {
      setNotice(t.error(message(e)));
    }
  };

  const forget = async () => {
    try {
      await commands.vpnForgetCredentials(selected);
    } catch (e) {
      setNotice(t.error(message(e)));
    }
    checkSaved();
  };

  const connect = async () => {
    setNotice(null);
    try {
      await commands.vpnConnect(selected, user || null, pass || null, otp || null, remember && !!pass);
    } catch (e) {
      setNotice(t.error(message(e)));
    }
    // Contraseña y código no se conservan en la interfaz.
    setPass("");
    setOtp("");
    checkSaved();
  };

  return (
    <div className="vpn-bar">
      <span className={`vpn-state ${state}`} title={status?.detail ?? ""}>
        {t.vpnState[state]}
        {status?.profile && !idle ? ` · ${label(status.profile)}` : ""}
      </span>
      {idle ? (
        <>
          <select value={selected} onChange={(e) => setSelected(e.target.value)} aria-label={t.vpnProfile}>
            {profiles.length === 0 && <option value="">{t.vpnNoProfiles}</option>}
            {profiles.map((p) => (
              <option key={p} value={p}>
                {label(p)}
              </option>
            ))}
          </select>
          {selected &&
            (confirmDelete ? (
              <>
                <button onClick={remove}>{t.vpnDeleteConfirm}</button>
                <button onClick={() => setConfirmDelete(false)}>{t.cancel}</button>
              </>
            ) : (
              <button onClick={() => setConfirmDelete(true)} title={t.vpnDelete} aria-label={t.vpnDelete}>
                ×
              </button>
            ))}
          {saved ? (
            <span className="vpn-saved">
              {t.vpnSaved}{" "}
              <button onClick={forget} title={t.vpnForgetHint}>
                {t.vpnForget}
              </button>
            </span>
          ) : (
            <>
              <input
                placeholder={t.vpnUser}
                value={user}
                onChange={(e) => setUser(e.target.value)}
                autoComplete="off"
              />
              <input
                type="password"
                placeholder={t.vpnPassword}
                value={pass}
                onChange={(e) => setPass(e.target.value)}
                autoComplete="off"
              />
            </>
          )}
          <input
            className="vpn-otp"
            placeholder={t.vpnOtp}
            value={otp}
            onChange={(e) => setOtp(e.target.value)}
            autoComplete="one-time-code"
            inputMode="numeric"
          />
          {!saved && (
            <label title={t.vpnRememberHint}>
              <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />{" "}
              {t.vpnRemember}
            </label>
          )}
          <button disabled={!selected} onClick={connect}>
            {t.vpnConnect}
          </button>
        </>
      ) : (
        <button onClick={() => commands.vpnDisconnect()}>{t.vpnDisconnect}</button>
      )}
      <form
        className="vpn-import"
        onSubmit={(e) => {
          e.preventDefault();
          if (path.trim()) doImport(path.trim(), false);
        }}
      >
        <input placeholder={t.vpnImportPlaceholder} value={path} onChange={(e) => setPath(e.target.value)} />
        <button type="submit">{t.vpnImport}</button>
      </form>
      {status?.state === "error" && status.detail && <span className="error">{status.detail}</span>}
      {notice && <span className="notice">{notice}</span>}
      {credsFile && (
        <span className="notice">
          {t.vpnCredentialsFile(credsFile.path)} <button onClick={saveCreds}>{t.vpnSaveKeychain}</button>
        </span>
      )}
      {confirm && (
        <span className="notice">
          {t.vpnScripts(confirm.detail)}{" "}
          <button onClick={() => doImport(confirm.path, true)}>{t.vpnImportAnyway}</button>
          <button onClick={() => setConfirm(null)}>{t.cancel}</button>
        </span>
      )}
    </div>
  );
}

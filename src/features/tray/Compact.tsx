import { useCallback, useEffect, useState } from "react";
import { commands, events, type Server_Serialize, type VpnStatus } from "../../bindings";
import { describeMsg, errorText, t } from "../../i18n";
import { EnvBadge } from "../servers/ServerPanel";

// `mi-vpn-1734000000000` → `mi-vpn`.
const label = (id: string) => id.replace(/-\d+$/, "");

/** Ventana de la barra de menú (ADR-013): VPN y servidores sin abrir el dashboard. */
export function Compact() {
  const [status, setStatus] = useState<VpnStatus | null>(null);
  const [profiles, setProfiles] = useState<string[]>([]);
  const [selected, setSelected] = useState("");
  const [saved, setSaved] = useState(false);
  const [otp, setOtp] = useState("");
  const [servers, setServers] = useState<Server_Serialize[]>([]);
  const [notice, setNotice] = useState<string | null>(null);

  // La ventana está precalentada: se refresca cada vez que se muestra.
  const refresh = useCallback(async () => {
    try {
      const list = await commands.vpnProfiles();
      setProfiles(list);
      setSelected((s) => (list.includes(s) ? s : (list[0] ?? "")));
      setServers(await commands.serverList());
      setStatus(await commands.vpnStatus());
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener("focus", refresh);
    const off = events.vpnStatus.listen(({ payload }) => setStatus(payload));
    return () => {
      window.removeEventListener("focus", refresh);
      off.then((f) => f());
    };
  }, [refresh]);

  useEffect(() => {
    if (selected) commands.vpnHasCredentials(selected).then(setSaved, () => setSaved(false));
  }, [selected]);

  const run = async (f: () => Promise<unknown>) => {
    setNotice(null);
    try {
      await f();
    } catch (e) {
      setNotice(t.error(errorText(e)));
    }
  };

  const state = status?.state ?? "disconnected";
  const idle = state === "disconnected" || state === "error";

  return (
    <main className="compact">
      <section className="compact-vpn">
        <span className={`vpn-state ${state}`}>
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
            {saved ? (
              <div className="row">
                <input
                  className="vpn-otp"
                  placeholder={t.vpnOtp}
                  value={otp}
                  onChange={(e) => setOtp(e.target.value)}
                  autoComplete="one-time-code"
                  inputMode="numeric"
                />
                <button
                  onClick={() =>
                    run(() => commands.vpnConnect(selected, null, null, otp || null, false)).then(() => setOtp(""))
                  }
                >
                  {t.vpnConnect}
                </button>
              </div>
            ) : (
              selected && <p className="hint">{t.trayNeedsCredentials}</p>
            )}
          </>
        ) : (
          <button onClick={() => run(commands.vpnDisconnect)}>{t.vpnDisconnect}</button>
        )}
        {state === "error" && status?.detail && <p className="error">{describeMsg(status.detail)}</p>}
      </section>
      <ul className="compact-servers">
        {servers.length === 0 && <li className="hint">{t.trayNoServers}</li>}
        {servers.map((s) => (
          <li key={s.id}>
            <button onClick={() => run(() => commands.terminalWindowOpen(s.id))}>
              {s.favorite ? "★ " : ""}
              {s.name}
            </button>
            <EnvBadge env={s.environment} />
          </li>
        ))}
      </ul>
      {notice && <p className="error">{notice}</p>}
      <footer className="row">
        <button onClick={() => commands.windowShowMain()}>{t.trayOpenApp}</button>
        <button onClick={() => commands.appQuit()}>{t.trayQuit}</button>
      </footer>
    </main>
  );
}

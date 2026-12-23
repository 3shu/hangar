import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, type VpnStatus_Serialize } from "../../bindings";
import { errorText, t } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";
import { vpnIo } from "./io";
import { activeProfile } from "./policy";
import { switchVpn, type Credentials } from "./switch";

/** Estado de la VPN y perfiles importados. Se llama una sola vez, en `App` (ADR-020). */
export function useVpn() {
  const [status, setStatus] = useState<VpnStatus_Serialize>({ state: "disconnected", profile: null, detail: null });
  const [profiles, setProfiles] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

  // Aquí y no en el formulario: el cambio sigue, y su error se ve, aunque se cierre.
  const [switching, setSwitching] = useState(false);
  const [failure, setFailure] = useState<{ profile: string; text: string } | null>(null);
  const abort = useRef<AbortController | null>(null);

  const connect = async (profile: string, c: Credentials) => {
    const active = activeProfile(status);
    const ctl = new AbortController();
    abort.current = ctl;
    setSwitching(true);
    setFailure(null);
    try {
      await switchVpn(profile, active === profile ? null : active, c, vpnIo, ctl.signal);
    } catch (e) {
      setFailure({ profile, text: t.error(errorText(e)) });
    }
    setSwitching(false);
  };

  /** Evita conectar la nueva si aún se está apagando la anterior. */
  const cancel = useCallback(() => abort.current?.abort(), []);

  const refresh = useCallback(async () => {
    try {
      setProfiles(await commands.vpnProfiles());
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    // Un evento es más nuevo que la foto pedida al montar.
    let seen = false;
    const off = events.vpnStatus.listen(({ payload }) => {
      seen = true;
      setStatus(payload);
    });
    commands.vpnStatus().then(
      (s) => {
        if (!seen) setStatus(s);
      },
      (e) => setError(errorText(e)),
    );
    return () => {
      window.removeEventListener(DATA_CHANGED, refresh);
      off.then((f) => f());
    };
  }, [refresh]);

  return { status, profiles, refresh, error, connect, cancel, switching, failure };
}

export type VpnData = ReturnType<typeof useVpn>;

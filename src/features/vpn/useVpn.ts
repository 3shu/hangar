import { useCallback, useEffect, useState } from "react";
import { commands, events, type VpnStatus_Serialize } from "../../bindings";
import { errorText } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";

/** Estado de la VPN y perfiles importados. Se llama una sola vez, en `App` (ADR-020). */
export function useVpn() {
  const [status, setStatus] = useState<VpnStatus_Serialize>({ state: "disconnected", profile: null, detail: null });
  const [profiles, setProfiles] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);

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

  return { status, profiles, refresh, error };
}

export type VpnData = ReturnType<typeof useVpn>;

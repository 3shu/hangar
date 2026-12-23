import { useCallback, useEffect, useState } from "react";
import { commands, type Key, type Server_Serialize } from "../../bindings";
import { errorText } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";

/** Inventario de servidores y llaves. Se llama una sola vez, en `App` (ADR-020). */
export function useServers() {
  const [servers, setServers] = useState<Server_Serialize[]>([]);
  const [keys, setKeys] = useState<Key[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [s, k] = await Promise.all([commands.serverList(), commands.keyList()]);
      setServers(s);
      setKeys(k);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
    setLoaded(true);
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    return () => window.removeEventListener(DATA_CHANGED, refresh);
  }, [refresh]);

  return { servers, keys, loaded, refresh, error };
}

export type ServersData = ReturnType<typeof useServers>;

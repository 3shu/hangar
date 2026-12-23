import { useCallback, useEffect, useRef, useState } from "react";
import { commands, events, type TunnelState, type TunnelView_Serialize } from "../../bindings";
import { errorText } from "../../i18n";
import { DATA_CHANGED } from "../config/ConfigSection";
import { withLatest } from "./form";

/** Túneles de todos los servidores. Se llama una sola vez, en `App` (ADR-020). */
export function useTunnels() {
  const [tunnels, setTunnels] = useState<TunnelView_Serialize[]>([]);
  const [error, setError] = useState<string | null>(null);
  // Último estado por evento: gana a una lista que llegue más tarde con una foto vieja.
  const latest = useRef(new Map<number, TunnelState>());

  const refresh = useCallback(async () => {
    try {
      setTunnels(withLatest(await commands.tunnelList(), latest.current));
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    refresh();
    window.addEventListener(DATA_CHANGED, refresh);
    const off = events.tunnelStatus.listen(({ payload }) => {
      latest.current.set(payload.id, payload.state);
      setTunnels((ts) => withLatest(ts, latest.current));
    });
    return () => {
      window.removeEventListener(DATA_CHANGED, refresh);
      off.then((f) => f());
    };
  }, [refresh]);

  return { tunnels, refresh, error };
}

export type TunnelsData = ReturnType<typeof useTunnels>;

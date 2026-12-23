import { useCallback, useEffect, useState } from "react";
import { commands, events, type Progress, type Transfer_Serialize } from "../../bindings";
import { errorText } from "../../i18n";

/** Transferencias de todos los servidores. Se llama una sola vez, en `App` (ADR-020). */
export function useTransfers() {
  const [transfers, setTransfers] = useState<Transfer_Serialize[]>([]);
  const [progress, setProgress] = useState(new Map<number, Progress>());
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setTransfers(await commands.transferList());
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }, []);

  useEffect(() => {
    refresh();
    const offP = events.transferProgress.listen(({ payload }) =>
      setProgress((m) => new Map(m).set(payload.id, payload.progress)),
    );
    const offF = events.transferFinished.listen(({ payload }) => {
      setProgress((m) => {
        const n = new Map(m);
        n.delete(payload.id);
        return n;
      });
      refresh();
    });
    return () => {
      offP.then((f) => f());
      offF.then((f) => f());
    };
  }, [refresh]);

  return { transfers, progress, refresh, error };
}

export type TransfersData = ReturnType<typeof useTransfers>;

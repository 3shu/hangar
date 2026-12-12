import type { TunnelInput_Deserialize, TunnelKind, TunnelState, Tunnel_Serialize } from "../../bindings";

/** Estado del formulario: todo texto, como lo dan los <input>. */
export interface TunnelForm {
  name: string;
  kind: TunnelKind;
  listenPort: string;
  targetHost: string;
  targetPort: string;
}

export const emptyTunnel: TunnelForm = {
  name: "",
  kind: "local",
  listenPort: "",
  targetHost: "",
  targetPort: "",
};

export function fromTunnel(t: Tunnel_Serialize): TunnelForm {
  return {
    name: t.name,
    kind: t.kind,
    listenPort: t.listenPort.toString(),
    targetHost: t.targetHost ?? "",
    targetPort: t.targetPort?.toString() ?? "",
  };
}

const port = (s: string) => (/^\d+$/.test(s.trim()) && +s >= 1 && +s <= 65535 ? +s : null);

/** `null` si un puerto no es un entero 1-65535. El resto (1024+, host) lo valida Rust. */
export function toInput(serverId: number, f: TunnelForm): TunnelInput_Deserialize | null {
  const listenPort = port(f.listenPort);
  if (listenPort === null) return null;
  if (f.kind === "dynamic") {
    return { serverId, name: f.name, kind: f.kind, listenPort, targetHost: null, targetPort: null };
  }
  const targetPort = port(f.targetPort);
  if (targetPort === null) return null;
  return { serverId, name: f.name, kind: f.kind, listenPort, targetHost: f.targetHost.trim(), targetPort };
}

/** `remote` es la etiqueta traducida del tipo remoto. */
export function describeTunnel(t: Tunnel_Serialize, remote: string): string {
  const dest = `${t.targetHost}:${t.targetPort}`;
  switch (t.kind) {
    case "local":
      return `localhost:${t.listenPort} → ${dest}`;
    case "dynamic":
      return `SOCKS localhost:${t.listenPort}`;
    case "remote":
      return `${remote} :${t.listenPort} → ${dest}`;
  }
}

/**
 * La lista de `tunnelList` es una foto que puede llegar después de un evento más
 * nuevo: el último estado recibido por evento gana.
 */
export function withLatest<T extends { id: number; state: TunnelState }>(list: T[], latest: Map<number, TunnelState>): T[] {
  return list.map((x) => {
    const s = latest.get(x.id);
    return s ? { ...x, state: s } : x;
  });
}

import type { Direction, Progress, Server_Serialize, Transfer_Serialize, TunnelView_Serialize } from "../../bindings";
import type { TabRef } from "./nav.ts";

/** Un túnel o una transferencia en curso, de cualquier servidor. */
export interface RunningItem {
  key: string;
  kind: "tunnel" | "transfer";
  serverId: number;
  server: string;
  tone: "on" | "busy" | "error";
  port?: number;
  /** Intento de reconexión del túnel. */
  attempt?: number;
  direction?: Direction;
  percent?: number;
}

/** Túneles no detenidos (los fallidos también: hay que verlos) y transferencias activas. */
export function runningItems(
  servers: Server_Serialize[],
  tunnels: TunnelView_Serialize[],
  transfers: Transfer_Serialize[],
  progress: Map<number, Progress>,
): RunningItem[] {
  const names = new Map(servers.map((s) => [s.id, s.name]));
  const items: RunningItem[] = [];
  for (const { id, serverId, listenPort, state } of tunnels) {
    const server = names.get(serverId);
    if (server === undefined || state.kind === "stopped") continue;
    const tone = state.kind === "active" ? "on" : state.kind === "failed" ? "error" : "busy";
    const attempt = state.kind === "retrying" ? state.attempt : undefined;
    items.push({ key: `tunnel-${id}`, kind: "tunnel", serverId, server, tone, port: listenPort, attempt });
  }
  for (const { id, serverId, direction, status } of transfers) {
    const server = names.get(serverId);
    if (server === undefined || status !== "running") continue;
    const percent = progress.get(id)?.percent ?? 0;
    items.push({ key: `transfer-${id}`, kind: "transfer", serverId, server, tone: "busy", direction, percent });
  }
  return items;
}

/** Servidores que usan ahora la VPN activa y perderán algo si se apaga. */
export function affectedServers(
  servers: Server_Serialize[],
  activeProfile: string | null,
  items: RunningItem[],
  tabs: TabRef[],
): string[] {
  if (!activeProfile) return [];
  const busy = new Set<number | null>([
    ...items.filter((x) => x.tone !== "error").map((x) => x.serverId),
    ...tabs.map((x) => x.serverId),
  ]);
  return servers.filter((s) => s.vpnProfile === activeProfile && busy.has(s.id)).map((s) => s.name);
}

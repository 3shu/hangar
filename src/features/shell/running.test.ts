import { test } from "node:test";
import assert from "node:assert/strict";
import type { Progress, Server_Serialize, Transfer_Serialize, TunnelState, TunnelView_Serialize } from "../../bindings";
import { affectedServers, runningItems } from "./running.ts";

const server = (id: number, name: string, vpnProfile: string | null): Server_Serialize => ({
  id,
  name,
  target: { kind: "alias", alias: name },
  environment: "development",
  favorite: false,
  notes: "",
  keyId: null,
  vpnProfile,
});
const servers = [server(1, "api", "corp-1"), server(2, "web", "corp-1"), server(3, "db", null)];

const tunnel = (id: number, serverId: number, state: TunnelState): TunnelView_Serialize => ({
  id,
  serverId,
  name: `t${id}`,
  kind: "local",
  listenPort: 15000 + id,
  targetHost: "localhost",
  targetPort: 5432,
  enabled: true,
  state,
});
const transfer = (id: number, serverId: number, status: Transfer_Serialize["status"]): Transfer_Serialize => ({
  id,
  serverId,
  direction: "upload",
  localPath: "/a",
  remotePath: "/b",
  status,
  bytes: 0,
  startedAt: 0,
  finishedAt: null,
  error: null,
});
const error = { code: "portInUse" } as const;
const none = new Map<number, Progress>();

test("tono por estado", () => {
  const states: TunnelState[] = [
    { kind: "active" },
    { kind: "starting" },
    { kind: "retrying", attempt: 3, error },
    { kind: "failed", error },
    { kind: "stopped" },
  ];
  const items = runningItems(servers, states.map((s, i) => tunnel(i + 1, 1, s)), [], none);
  assert.deepEqual(items.map((x) => x.tone), ["on", "busy", "busy", "error"]);
  assert.equal(items[2].attempt, 3);
  assert.equal(items[0].port, 15001);
});

test("transferencias: solo las que corren, con su porcentaje", () => {
  const progress = new Map([[1, { bytes: 1, percent: 64, rate: "", eta: "" }]]);
  const items = runningItems(
    servers,
    [],
    [transfer(1, 2, "running"), transfer(2, 2, "running"), transfer(3, 2, "completed"), transfer(4, 2, "failed")],
    progress,
  );
  assert.deepEqual(items.map((x) => x.percent), [64, 0]);
  assert.equal(items[0].server, "web");
  assert.equal(items[0].direction, "upload");
});

test("túneles antes que transferencias, en el orden recibido", () => {
  const items = runningItems(
    servers,
    [tunnel(9, 3, { kind: "active" }), tunnel(2, 1, { kind: "active" })],
    [transfer(1, 1, "running")],
    none,
  );
  assert.deepEqual(items.map((x) => x.key), ["tunnel-9", "tunnel-2", "transfer-1"]);
});

test("servidor desconocido: se omite", () => {
  assert.deepEqual(runningItems(servers, [tunnel(1, 99, { kind: "active" })], [transfer(1, 99, "running")], none), []);
});

test("servidores afectados al apagar la VPN activa", () => {
  const items = runningItems(servers, [tunnel(1, 1, { kind: "active" }), tunnel(2, 1, { kind: "starting" })], [], none);
  const tabs = [
    { id: 1, serverId: 2 },
    { id: 2, serverId: 3 },
    { id: 3, serverId: null },
  ];
  assert.deepEqual(affectedServers(servers, "corp-1", items, tabs), ["api", "web"]);
  assert.deepEqual(affectedServers(servers, null, items, tabs), []);
  const failed = runningItems(servers, [tunnel(1, 1, { kind: "failed", error })], [], none);
  assert.deepEqual(affectedServers(servers, "corp-1", failed, []), []);
});

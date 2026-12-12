import { test } from "node:test";
import assert from "node:assert/strict";
import { describeTunnel, emptyTunnel, fromTunnel, toInput, withLatest } from "./form.ts";

const pg = { ...emptyTunnel, name: "pg", listenPort: " 15432 ", targetHost: " db ", targetPort: "5432" };

test("local: puertos numéricos y destino", () => {
  assert.deepEqual(toInput(3, pg), {
    serverId: 3,
    name: "pg",
    kind: "local",
    listenPort: 15432,
    targetHost: "db",
    targetPort: 5432,
  });
});

test("dynamic anula el destino", () => {
  const i = toInput(1, { ...pg, kind: "dynamic" });
  assert.equal(i?.targetHost, null);
  assert.equal(i?.targetPort, null);
});

test("puerto no numérico → null", () => {
  for (const listenPort of ["abc", "", "2.5", "70000"]) assert.equal(toInput(1, { ...pg, listenPort }), null, listenPort);
  assert.equal(toInput(1, { ...pg, targetPort: "x" }), null);
});

test("ida y vuelta", () => {
  const t = { id: 1, enabled: false, ...toInput(3, pg)! };
  assert.deepEqual(fromTunnel(t), { ...pg, listenPort: "15432", targetHost: "db" });
});

test("describeTunnel para los tres tipos", () => {
  const base = { id: 1, serverId: 1, name: "t", enabled: false };
  assert.equal(
    describeTunnel({ ...base, kind: "local", listenPort: 15432, targetHost: "db", targetPort: 5432 }, "remote"),
    "localhost:15432 → db:5432",
  );
  assert.equal(
    describeTunnel({ ...base, kind: "dynamic", listenPort: 1080, targetHost: null, targetPort: null }, "remote"),
    "SOCKS localhost:1080",
  );
  assert.equal(
    describeTunnel({ ...base, kind: "remote", listenPort: 9000, targetHost: "localhost", targetPort: 3000 }, "remoto"),
    "remoto :9000 → localhost:3000",
  );
});

test("los estados de los eventos ganan a la lista", () => {
  const row = { id: 1, serverId: 1, name: "t", enabled: true, kind: "dynamic" as const, listenPort: 1080, targetHost: null, targetPort: null };
  const list = [{ ...row, state: { kind: "starting" as const } }, { ...row, id: 2, state: { kind: "stopped" as const } }];
  const merged = withLatest(list, new Map([[1, { kind: "active" as const }]]));
  assert.deepEqual(merged.map((x) => x.state.kind), ["active", "stopped"]);
});

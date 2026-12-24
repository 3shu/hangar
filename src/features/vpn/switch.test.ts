import { test } from "node:test";
import assert from "node:assert/strict";
import { switchVpn, type Credentials, type VpnIo } from "./switch.ts";

const creds: Credentials = { user: "", password: "", otp: "123456", remember: false };

function fakeIo(fail: Partial<Record<"disconnect" | "connect", Error>> = {}) {
  const calls: string[] = [];
  const io: VpnIo = {
    disconnectAndWait: async () => {
      calls.push("disconnect");
      if (fail.disconnect) throw fail.disconnect;
    },
    connect: async (id) => {
      calls.push(`connect ${id}`);
      if (fail.connect) throw fail.connect;
    },
  };
  return { io, calls };
}

test("orden: apaga la activa antes de conectar la nueva", async () => {
  const a = fakeIo();
  await switchVpn("b-2", "a-1", creds, a.io);
  assert.deepEqual(a.calls, ["disconnect", "connect b-2"]);
  const b = fakeIo();
  await switchVpn("b-2", null, creds, b.io);
  assert.deepEqual(b.calls, ["connect b-2"]);
});

test("si la desconexión no termina, no se intenta conectar", async () => {
  const { io, calls } = fakeIo({ disconnect: new Error("timeout") });
  await assert.rejects(switchVpn("b-2", "a-1", creds, io), /timeout/);
  assert.deepEqual(calls, ["disconnect"]);
});

test("el error de conexión llega a quien llamó", async () => {
  const { io } = fakeIo({ connect: new Error("rechazada") });
  await assert.rejects(switchVpn("b-2", "a-1", creds, io), /rechazada/);
});

test("cancelar mientras se apaga la activa impide conectar la nueva", async () => {
  const { io, calls } = fakeIo();
  const abort = new AbortController();
  const slow: VpnIo = {
    ...io,
    disconnectAndWait: async () => {
      await io.disconnectAndWait();
      abort.abort();
    },
  };
  await switchVpn("b-2", "a-1", creds, slow, abort.signal);
  assert.deepEqual(calls, ["disconnect"]);
});

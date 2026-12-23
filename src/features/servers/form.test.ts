import { test } from "node:test";
import assert from "node:assert/strict";
import { emptyForm, fromServer, toInput, describeTarget } from "./form.ts";

test("formulario de host ida y vuelta", () => {
  const f = { ...emptyForm, name: "db", mode: "host" as const, host: "10.0.0.5", port: " 2222 ", user: "deploy" };
  const input = toInput(f);
  assert.deepEqual(input?.target, { kind: "host", host: "10.0.0.5", port: 2222, user: "deploy" });
  assert.deepEqual(fromServer({ id: 1, ...input!, target: { kind: "host", host: "10.0.0.5", port: 2222, user: "deploy" } }), {
    ...f,
    port: "2222",
  });
});

test("puerto y usuario vacíos son null; el alias ignora host", () => {
  const f = { ...emptyForm, mode: "host" as const, host: "h", user: "  " };
  assert.deepEqual(toInput(f)?.target, { kind: "host", host: "h", port: null, user: null });
  assert.deepEqual(toInput({ ...f, mode: "alias", alias: "web" })?.target, { kind: "alias", alias: "web" });
});

test("puerto inválido", () => {
  for (const port of ["0", "65536", "22a", "-1", "2.5"]) {
    assert.equal(toInput({ ...emptyForm, mode: "host", host: "h", port }), null, port);
  }
});

test("llave: id numérico o null, ida y vuelta", () => {
  const f = { ...emptyForm, name: "web", alias: "web", keyId: "3" };
  const input = toInput(f)!;
  assert.equal(input.keyId, 3);
  assert.equal(toInput({ ...f, keyId: "" })?.keyId, null);
  assert.equal(fromServer({ id: 1, ...input, keyId: 3 }).keyId, "3");
  assert.equal(fromServer({ id: 1, ...input, keyId: null }).keyId, "");
});

test("VPN requerida: \"\" ↔ null", () => {
  const f = { ...emptyForm, name: "web", alias: "web", vpnProfile: "corp-1" };
  const input = toInput(f)!;
  assert.equal(input.vpnProfile, "corp-1");
  assert.equal(toInput({ ...f, vpnProfile: "" })?.vpnProfile, null);
  assert.equal(fromServer({ id: 1, ...input, keyId: null, vpnProfile: "corp-1" }).vpnProfile, "corp-1");
  assert.equal(fromServer({ id: 1, ...input, keyId: null, vpnProfile: null }).vpnProfile, "");
});

test("destino legible: alias, o usuario y puerto solo si están", () => {
  assert.equal(describeTarget({ kind: "alias", alias: "bastion" }), "bastion");
  assert.equal(describeTarget({ kind: "host", host: "a.example.com", user: "deploy", port: 2222 }), "deploy@a.example.com:2222");
  assert.equal(describeTarget({ kind: "host", host: "a.example.com", user: null, port: null }), "a.example.com");
});

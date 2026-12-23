import { test } from "node:test";
import assert from "node:assert/strict";
import { profileLabel, vpnPolicy } from "./policy.ts";

const st = (state: "disconnected" | "connecting" | "connected" | "reconnecting" | "error", profile: string | null = null) => ({
  state,
  profile,
  detail: null,
});
const profiles = ["corp-1", "lab-2"];

test("política de VPN (spec 7.3)", () => {
  assert.deepEqual(vpnPolicy(null, st("connected", "corp-1"), profiles), { kind: "none" });
  assert.deepEqual(vpnPolicy("corp-1", st("connected", "corp-1"), profiles), { kind: "ok", required: "corp-1" });
  assert.deepEqual(vpnPolicy("corp-1", st("connecting", "corp-1"), profiles), { kind: "pending", required: "corp-1" });
  assert.deepEqual(vpnPolicy("corp-1", st("reconnecting", "corp-1"), profiles), { kind: "pending", required: "corp-1" });
  assert.deepEqual(vpnPolicy("corp-1", st("connected", "lab-2"), profiles), {
    kind: "switch",
    required: "corp-1",
    active: "lab-2",
  });
  assert.deepEqual(vpnPolicy("corp-1", st("disconnected"), profiles), { kind: "switch", required: "corp-1", active: null });
  assert.deepEqual(vpnPolicy("corp-1", st("error", "corp-1"), profiles), { kind: "switch", required: "corp-1", active: null });
  assert.deepEqual(vpnPolicy("gone-9", st("connected", "corp-1"), profiles), { kind: "missing", required: "gone-9" });
});

test("nombre visible de un perfil", () => {
  assert.equal(profileLabel("mi-vpn-1734000000000"), "mi-vpn");
  assert.equal(profileLabel("corp"), "corp");
});

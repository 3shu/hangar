import { test } from "node:test";
import assert from "node:assert/strict";
import { parseTabs } from "./tabs.ts";

test("sin datos o con datos corruptos no hay pestañas", () => {
  assert.deepEqual(parseTabs(null), []);
  assert.deepEqual(parseTabs("no es json"), []);
  assert.deepEqual(parseTabs('{"id":1}'), []);
  assert.deepEqual(parseTabs("[null]"), []);
});

test("formato anterior: solo ids", () => {
  assert.deepEqual(parseTabs("[4,5]"), [
    { id: 4, serverId: null },
    { id: 5, serverId: null },
  ]);
});

test("cada pestaña conserva su servidor; las entradas inválidas se descartan", () => {
  assert.deepEqual(parseTabs('[{"id":4,"serverId":7,"label":"api","env":"production"},{"serverId":1}]'), [
    { id: 4, serverId: 7, label: "api", env: "production" },
  ]);
});

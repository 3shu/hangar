import { test } from "node:test";
import assert from "node:assert/strict";
import { formatShortcut, search } from "./search.ts";

const id = (s: string) => s;

test("search: todas las palabras, sin mayúsculas ni acentos", () => {
  const items = ["Producción API", "staging api", "Conectar VPN · oficina", "db-prod"];
  assert.deepEqual(search(items, "PRODUCCION", id), ["Producción API"]);
  assert.deepEqual(search(items, "api prod", id), ["Producción API"]);
  assert.deepEqual(search(items, "vpn ofi", id), ["Conectar VPN · oficina"]);
  assert.deepEqual(search(items, "nada", id), []);
  assert.deepEqual(search(items, "  ", id), items);
});

test("search: primero lo que empieza antes", () => {
  assert.deepEqual(search(["my-prod", "prod-db", "xprod"], "prod", id), ["prod-db", "xprod", "my-prod"]);
});

test("formatShortcut", () => {
  assert.equal(formatShortcut("shift+super+KeyK"), "⇧⌘K");
  assert.equal(formatShortcut("alt+Space"), "⌥Space");
});

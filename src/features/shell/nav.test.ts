import { test } from "node:test";
import assert from "node:assert/strict";
import { activateTab, closeTab, currentServer, openSection, selectServer, type Nav, type Section } from "./nav.ts";

const tabs = [
  { id: 1, serverId: null },
  { id: 2, serverId: 7 },
  { id: 3, serverId: 7 },
];
const at = (serverId: number | null, tabId: number | null, section: Section | null = null): Nav => ({
  section,
  serverId,
  tabId,
});

test("seleccionar un servidor", () => {
  assert.deepEqual(selectServer(at(null, 1), 7, tabs), at(7, 3)); // la última abierta
  assert.deepEqual(selectServer(at(7, 2), 7, tabs), at(7, 2)); // no cambia si ya es suya
  assert.deepEqual(selectServer(at(7, 2), 9, tabs), at(9, null)); // sin terminal
  assert.deepEqual(selectServer(at(7, 2, "repos"), 7, tabs), at(7, 2)); // sale de la sección
});

test("abrir una sección conserva servidor y pestaña", () => {
  assert.deepEqual(openSection(at(7, 2), "settings"), at(7, 2, "settings"));
});

test("la pestaña activa decide el servidor", () => {
  assert.deepEqual(activateTab(at(7, 2, "keys"), tabs[0]), at(null, 1));
  assert.deepEqual(activateTab(at(null, 1), tabs[1]), at(7, 2));
});

test("cerrar pestañas", () => {
  assert.deepEqual(closeTab(at(7, 3), 3, tabs), at(7, 2));
  assert.deepEqual(closeTab(at(7, 2), 2, tabs.slice(0, 2)), at(7, null));
  assert.deepEqual(closeTab(at(null, 1), 1, tabs), at(7, 3));
  assert.deepEqual(closeTab(at(null, 1), 1, tabs.slice(0, 1)), at(null, null));
  assert.deepEqual(closeTab(at(7, 2), 1, tabs), at(7, 2)); // cerrar otra no mueve nada
});

test("servidor borrado con su pestaña abierta", () => {
  assert.equal(currentServer(at(7, 2), [{ id: 9 }]), null);
  assert.deepEqual(currentServer(at(7, 2), [{ id: 7 }]), { id: 7 });
});

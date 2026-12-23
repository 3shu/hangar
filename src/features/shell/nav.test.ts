import { test } from "node:test";
import assert from "node:assert/strict";
import {
  activateTab,
  closeTab,
  currentServer,
  initialNav,
  openSection,
  ORPHAN,
  orphanNav,
  orphanTabs,
  selectServer,
  type Nav,
  type Section,
} from "./nav.ts";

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

test("servidor borrado: su pestaña queda huérfana y un id reutilizado no la hereda", () => {
  const tabs = [
    { id: 1, serverId: null },
    { id: 2, serverId: 5 },
  ];
  const ids = new Set([3]);
  const after = orphanTabs(tabs, ids);
  assert.deepEqual(after, [
    { id: 1, serverId: null },
    { id: 2, serverId: ORPHAN },
  ]);
  const nav = orphanNav({ section: null, serverId: 5, tabId: 2 }, ids);
  assert.deepEqual(nav, { section: null, serverId: ORPHAN, tabId: 2 });
  // SQLite reutiliza el 5 para un servidor nuevo.
  assert.deepEqual(selectServer(nav, 5, after), { section: null, serverId: 5, tabId: null });
  // Cerrarla pasa a la última pestaña, como una local.
  assert.deepEqual(closeTab(nav, 2, after), { section: null, serverId: null, tabId: 1 });
});

test("sin nada que cambiar devuelve lo mismo, para no renderizar en bucle", () => {
  const tabs = [
    { id: 1, serverId: null },
    { id: 2, serverId: 3 },
    { id: 4, serverId: ORPHAN },
  ];
  const nav = { section: null, serverId: ORPHAN, tabId: 4 };
  assert.equal(orphanTabs(tabs, new Set([3])), tabs);
  assert.equal(orphanNav(nav, new Set([3])), nav);
  assert.deepEqual(orphanNav({ section: null, serverId: 9, tabId: null }, new Set()), initialNav);
});

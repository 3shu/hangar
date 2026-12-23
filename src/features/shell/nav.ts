/** Navegación de la ventana principal (ADR-020): qué se ve y a qué servidor pertenece. */

export type Section = "repos" | "activity" | "keys" | "settings";

/**
 * `serverId` de una pestaña cuyo servidor se borró. SQLite reutiliza los ids: con el
 * antiguo, un servidor nuevo heredaría la terminal de otro. Nunca es un id real.
 */
export const ORPHAN = -1;

export interface TabRef {
  id: number;
  /** `null` en las terminales locales; `ORPHAN` si el servidor ya no existe. */
  serverId: number | null;
}

export interface Nav {
  /** `null` = área de servidor y terminales. */
  section: Section | null;
  serverId: number | null;
  tabId: number | null;
}

export const initialNav: Nav = { section: null, serverId: null, tabId: null };

/** El servidor y la pestaña se conservan: al volver, todo sigue igual. */
export const openSection = (n: Nav, section: Section): Nav => ({ ...n, section });

export const activateTab = (_: Nav, tab: TabRef): Nav => ({ section: null, serverId: tab.serverId, tabId: tab.id });

const last = (tabs: TabRef[]): TabRef | undefined => tabs[tabs.length - 1];
const lastOf = (tabs: TabRef[], serverId: number) => last(tabs.filter((x) => x.serverId === serverId))?.id ?? null;

/** Activa la terminal del servidor si tiene una; si no, `tabId` queda en `null`. */
export function selectServer(n: Nav, id: number, tabs: TabRef[]): Nav {
  const keep = tabs.some((x) => x.id === n.tabId && x.serverId === id);
  return { section: null, serverId: id, tabId: keep ? n.tabId : lastOf(tabs, id) };
}

/** `tabs` incluye la que se cierra. */
export function closeTab(n: Nav, id: number, tabs: TabRef[]): Nav {
  if (n.tabId !== id) return n;
  const rest = tabs.filter((x) => x.id !== id);
  if (n.serverId !== null && n.serverId !== ORPHAN) return { ...n, tabId: lastOf(rest, n.serverId) };
  const next = last(rest);
  return { ...n, serverId: next?.serverId ?? null, tabId: next?.id ?? null };
}

const missing = (serverId: number | null, ids: Set<number>) =>
  serverId !== null && serverId !== ORPHAN && !ids.has(serverId);

/** Marca las pestañas de servidores borrados. Devuelve la misma lista si no hay cambios. */
export function orphanTabs<T extends TabRef>(tabs: T[], ids: Set<number>): T[] {
  if (!tabs.some((x) => missing(x.serverId, ids))) return tabs;
  return tabs.map((x) => (missing(x.serverId, ids) ? { ...x, serverId: ORPHAN } : x));
}

/** Lo mismo para la navegación: suelta el servidor borrado y conserva su terminal. */
export function orphanNav(n: Nav, ids: Set<number>): Nav {
  return missing(n.serverId, ids) ? { ...n, serverId: n.tabId === null ? null : ORPHAN } : n;
}

/** `null` si no hay servidor o se borró con la pestaña abierta. */
export function currentServer<S extends { id: number }>(n: Nav, servers: S[]): S | null {
  return servers.find((s) => s.id === n.serverId) ?? null;
}

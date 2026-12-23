import type { Environment } from "../../bindings";

/** Lo que se guarda de cada pestaña para reconstruirla si el webview se recarga. */
export interface SavedTab {
  /** Id de la sesión en Rust. */
  id: number;
  /** `null` en las terminales locales. */
  serverId: number | null;
  label?: string;
  env?: Environment;
}

/** Lee lo guardado. Acepta el formato anterior (solo ids) y descarta lo que no entiende. */
export function parseTabs(raw: string | null): SavedTab[] {
  let list: unknown;
  try {
    list = JSON.parse(raw ?? "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(list)) return [];
  return list
    .map((x) => (typeof x === "number" ? { id: x } : x))
    .filter((x): x is Partial<SavedTab> & { id: number } => typeof x?.id === "number")
    .map(({ id, serverId, label, env }) => ({
      id,
      serverId: serverId ?? null,
      ...(label !== undefined && { label }),
      ...(env !== undefined && { env }),
    }));
}

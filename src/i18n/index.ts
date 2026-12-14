import { commands, type AppError, type Msg, type UiLanguage } from "../bindings";
import { en, type Messages } from "./en";
import { es } from "./es";

// Record sobre el tipo generado: un idioma nuevo en Rust rompe tsc hasta traducirlo.
const dictionaries: Record<UiLanguage, Messages> = { en, es };

// ponytail: idioma fijo al arrancar; un selector en la app necesitará un contexto React.
export let t: Messages = en;

export async function initLanguage(): Promise<void> {
  const lang = await commands.systemUiLanguage().catch((): UiLanguage => "en");
  t = dictionaries[lang];
  document.documentElement.lang = lang;
}

/** Texto de un `Msg` del backend en el idioma actual (ADR-012). */
export function describeMsg(m: Msg): string {
  return (t.msg[m.code] as (m: Msg) => string)(m);
}

/** Texto de cualquier error: un `AppError` del backend o una excepción de JS. */
export function errorText(e: unknown): string {
  const m = (e as Partial<AppError> | null)?.message;
  if (Array.isArray(m)) return m.map(describeMsg).join("; ");
  if (m && typeof m === "object" && "code" in m) return describeMsg(m);
  return e instanceof Error ? e.message : String(e);
}

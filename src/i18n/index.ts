import { commands, type UiLanguage } from "../bindings";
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

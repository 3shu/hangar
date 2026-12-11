# ADR-009: Idioma de la interfaz y del terminal

**Estado:** Aceptado (Fase 1, 2026-12-11)

## Contexto

La spec (sección 10) pide textos preparados para español e inglés. La app debe
seguir el idioma del sistema. Hay dos idiomas distintos en juego:

- El de la **interfaz** (React).
- El `LANG` del **PTY**, que afecta a la codificación y al formato de los
  programas del terminal. Una app lanzada desde Finder no hereda `LANG`.

## Decisión

**Interfaz.** Rust lee `NSLocale.preferredLanguages` (respeta el idioma por app
de Ajustes del Sistema) y el comando `system_ui_language` devuelve el primer
idioma soportado (`es` | `en`), con `en` si ninguno lo es. No se usa
`navigator.languages`: en WKWebView depende de las localizaciones del bundle.

Los textos viven en un diccionario tipado sin dependencias (`src/i18n/`):
`en.ts` define las claves y `es.ts` se tipa contra él, así que una traducción
faltante es un error de `tsc`. El idioma se fija al arrancar; cambiarlo
requiere reiniciar la app.

`Info.plist` declara `CFBundleLocalizations = [en, es]` para que macOS ofrezca
el selector de idioma por app.

**Terminal.** `LANG` se elige en este orden:

1. El `LANG` heredado, si es UTF-8.
2. `<NSLocale.currentLocale>.UTF-8`, si existe en `/usr/share/locale`
   (p. ej. `en_CR.UTF-8` no existe en macOS).
3. `en_US.UTF-8`.

No se mezcla con el idioma de la interfaz: el locale del terminal es formato y
codificación, no traducción.

## Alternativas descartadas

- **i18next / react-intl:** potentes (plurales ICU, carga diferida), pero
  innecesarios con pocos textos. Se reconsideran si aparecen plurales complejos
  o un tercer idioma.
- **`navigator.languages`:** no fiable en WKWebView sin localizaciones en el
  bundle.

## Consecuencias

- Todo texto visible pasa por `t`; los textos sueltos en JSX son deuda.
- Un selector de idioma dentro de la app requerirá estado reactivo (contexto)
  en lugar del idioma fijo al arrancar.

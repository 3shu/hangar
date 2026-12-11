# ADR-008: Identidad de firma

**Estado:** Aceptado provisionalmente (Fase 0, 2026-12-11). **Se revisa antes de la Fase 2.**

## Contexto
El helper privilegiado (`SMAppService`) y los ACL de Keychain dependen de una identidad de firma estable (R7). Hoy no hay cuenta de Apple Developer de pago ni certificado Developer ID.

## Decisión
- Fases 0 y 1: builds locales sin firmar o con firma ad-hoc (`tauri dev` / `tauri build`).
- Antes de empezar la Fase 2: obtener una cuenta de Apple Developer, crear un certificado Developer ID Application y registrar aquí el Team ID y el nombre de la identidad. Desde entonces, todos los builds usan esa misma identidad.

## Consecuencias
- Mientras se usa firma ad-hoc, Keychain puede volver a pedir acceso tras cada rebuild. En las Fases 0 y 1 no se usa Keychain, así que no afecta.
- Si no se consigue la cuenta a tiempo, la Fase 2 se queda en la opción C (elevación por diálogo) y el ADR-001 lo refleja.

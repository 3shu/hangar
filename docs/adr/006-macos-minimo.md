# ADR-006: Versión mínima de macOS

**Estado:** Aceptado (Fase 0, 2026-12-11)

## Decisión
macOS 13 (Ventura), solo en Apple Silicon. Se fija en `bundle.macOS.minimumSystemVersion` de `tauri.conf.json`.

## Motivo
`SMAppService` (opción A del helper privilegiado de VPN, ADR-001) requiere macOS 13. Es un uso personal en un equipo actual, así que soportar versiones anteriores no aporta nada.

## Consecuencias
Se pueden usar APIs disponibles desde macOS 13 sin comprobar la versión en tiempo de ejecución.

# ADR-004: Generación de tipos Rust → TypeScript

**Estado:** Aceptado (Fase 0, 2026-12-11)

## Contexto
Los contratos IPC entre Rust y React no deben desincronizarse. Las opciones eran `tauri-specta` (tipos y wrappers tipados de los comandos) y `ts-rs` (solo tipos).

## Decisión
`tauri-specta =2.0.0-rc.30` con `specta =2.0.0-rc.29` y `specta-typescript =0.0.16`, todas con **versión exacta**.

- Los comandos se registran con `collect_commands!`, que necesita Tauri ≥ 2.13.
- Salida: `src/bindings/index.ts`, regenerada en cada `tauri dev` (debug) y con `cargo test export_bindings`.
- CI regenera los bindings y falla si `src/bindings` difiere del commit.

## Consecuencias
- Además de los tipos se generan los wrappers de los comandos (`commands.appInfo()`), así que no hay `invoke("...")` escritos a mano.
- Riesgo: la rama 2.x sigue en RC. Al actualizar, mover las tres versiones exactas a la vez y revisar el diff de los bindings. Si la API se rompe sin solución, el plan B es `ts-rs` con wrappers manuales.

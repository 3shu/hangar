# Validación de la Fase 7

## Activity Center, redacción y retención (ADR-015)

Automatizada: `cd src-tauri && cargo test --lib redact activity::`. Incluye la prueba
canaria (`canario_ausente_de_logs_y_base`): el secreto pasa por `tracing`, la
actividad y `transfers.error`, y no aparece en ningún archivo del directorio de datos.

Manual con `pnpm tauri dev`:

1. Conectar y desconectar la VPN, abrir un SSH, levantar un túnel, hacer una
   transferencia y un fetch: cada acción aparece en «Actividad» con su entidad y su estado.
2. Un push contra `https://u:CANARIO@…` muestra el error con `***`, y
   `grep -r CANARIO ~/Library/Application\ Support/dev.hangar.app ~/Library/Logs/dev.hangar.app`
   no encuentra nada.
3. La retención en 1 día se conserva tras reiniciar.

| Fecha | Resultado | Notas |
|-------|-----------|-------|
| 2026-12-14 | OK | Recorrido completo. |

# ADR-005: Acceso a SQLite y migraciones

**Estado:** Aceptado (Fase 3, 2026-12-11).

## Contexto
La Fase 3 introduce persistencia (servidores, llaves, requisitos de VPN; sección 9 de la spec): SQLite en modo WAL, migraciones versionadas y copia de seguridad antes de migrar. Es una app de un solo usuario con poca escritura; no hay backend.

## Decisión
- **`rusqlite =0.44.0` con la feature `bundled`**: SQLite compilado dentro del binario, misma versión en todos los macOS. Acceso síncrono.
- **Una `Connection` detrás de un `Mutex`** en el estado de Tauri. Las consultas son de microsegundos; los comandos que la usan son síncronos o la toman en `spawn_blocking`.
- **Migraciones propias con `PRAGMA user_version`**: una lista ordenada de scripts SQL en el código; al abrir se aplican, en una transacción, los que faltan. Sin crate de migraciones: son ~20 líneas.
- **Copia de seguridad antes de migrar**: si la base existe y hay migraciones pendientes, `VACUUM INTO 'hangar.db.bak-v<N>'` antes de aplicarlas.
- Archivo `hangar.db` en `app_data_dir`, permisos 0600. Al abrir: `journal_mode=WAL`, `foreign_keys=ON`, `busy_timeout`.
- **Sin secretos en la base** (sección 8): solo metadatos y referencias a Keychain. Una prueba con secreto canario lo verifica cuando haya datos que lo justifiquen.
- Los perfiles VPN ya importados siguen en disco (Fase 2); no se migran a la base en esta fase.

## Alternativas descartadas
- **`sqlx`:** asíncrono y con verificación de consultas en compilación, pero exige `DATABASE_URL` o datos offline en el build y aporta poco a una base local pequeña.
- **`tauri-plugin-sql`:** expone SQL al frontend; contradice la regla de no exponer recursos internos al webview.
- **`rusqlite_migration` / `refinery`:** resuelven lo que `user_version` ya resuelve.
- **Pool de conexiones (`r2d2`):** innecesario con un solo usuario y escrituras esporádicas.

## Consecuencias
- Un solo escritor a la vez; suficiente para el volumen previsto. Si una consulta larga bloquease la UI, se pasaría a una conexión de solo lectura aparte.
- `bundled` añade ~1 MB al binario y tiempo de compilación la primera vez.
- Las migraciones solo avanzan; un error deja la base en la versión anterior (transacción) y la copia `.bak` a mano.

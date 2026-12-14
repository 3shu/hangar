# ADR-016: Exportación e importación de configuración

**Estado:** Aceptado (Fase 7, 2026-12-14).

## Contexto
Hangar no sincroniza nada, así que la spec (sección 9) pide exportar e importar la configuración para tener un respaldo y poder migrar a otro equipo. El archivo no lleva secretos, llaves `.pem` ni perfiles `.ovpn`, solo metadatos y rutas. Las llaves y los perfiles se respaldan aparte. Un criterio del MVP (sección 14) exige que la exportación y la importación funcionen.

Lo exportable está en SQLite:
- servidores, con su llave y su perfil VPN requerido;
- llaves, con su ruta y si son referencia o copia;
- túneles;
- repositorios;
- `settings` (el atajo del launcher y la retención de la actividad).

Los identificadores numéricos son locales a cada base, así que no sirven para enlazar un objeto con otro en un equipo distinto.

## Decisión
1. **Formato:** JSON legible, con una versión.
   ```json
   { "format": "hangar-config", "version": 1, "exportedAt": 1765750000,
     "servers": [{ "name", "target", "environment", "favorite", "notes", "key": "nombre-llave"|null, "vpnProfile": "id"|null }],
     "keys": [{ "name", "path" }],
     "tunnels": [{ "name", "server": "nombre-servidor", "kind", "listenPort", "targetHost", "targetPort" }],
     "repositories": [{ "name", "path" }],
     "settings": { "launcher.shortcut": "…", "activity.retention_days": "90" } }
   ```
   Las relaciones se guardan **por nombre**, que es único en cada tabla, y no por id. De `settings` solo se exportan esas dos claves conocidas.
2. **Lo que queda fuera:** el historial de transferencias y de actividad, los perfiles VPN como archivos, el contenido de las llaves, las credenciales de Keychain y el estado de los túneles. `vpnProfile` es solo el id de la carpeta del perfil.
3. **Exportar:** `config_export(path)`. La ruta debe ser absoluta, con extensión `.json` y validada como las demás (sin caracteres de control y de 4096 bytes como máximo). Si el archivo ya existe, el comando devuelve `NeedsConfirmation(Overwrites)` y solo lo sobrescribe si se repite con `overwrite`. El archivo se crea con 0600, porque los nombres de host, los usuarios y las rutas son datos privados aunque no sean secretos.
4. **Importar:** `config_import(path)` **fusiona sin pisar** lo que ya hay.
   - Un elemento cuyo nombre ya existe se omite y no se actualiza.
   - **Llaves:** entran siempre como referencia a su ruta, nunca como copia, porque la copia del otro equipo no viaja. Si el archivo no existe en este equipo, la llave se omite con un aviso. La importación no cambia permisos: eso se hace al conectar, como hasta ahora.
   - **Servidores:** pasan por la validación de `store::create`. Si su llave no se importó, el servidor entra sin llave y queda un aviso. Si su perfil VPN no existe, se conserva el id y queda un aviso; la interfaz ya muestra los perfiles inexistentes (spec 7.3).
   - **Túneles:** entran **desactivados** (`enabled = 0`), para que un archivo importado no levante procesos al arrancar.
   - **Repositorios:** se omiten con un aviso si la carpeta no existe o no es un repositorio (no tiene `.git`, que es una carpeta en un clon y un archivo en un worktree).
   - **`settings`:** solo se escriben las claves que faltan, con los mismos rangos que sus comandos. Un atajo importado se registra en el siguiente arranque.
   - Todo ocurre en **una transacción**: un error de SQLite no deja una importación a medias. Los avisos no son errores.
   - El comando devuelve un resumen: cuántos se añadieron y cuántos se omitieron por tipo, y la lista de avisos como `Msg` (ADR-012).
   - El archivo debe ser regular, de 5 MB como máximo, con `format` igual a `hangar-config` y `version` igual a 1. Si no, se rechaza antes de tocar nada.
5. **Actividad:** cada exportación e importación queda en el Activity Center (módulo `config`, migración 9 para ampliar el `CHECK`).
6. **Interfaz:** una sección «Configuración» en la barra lateral, con un campo de ruta (acepta `~`), un botón para exportar y otro para importar, y el resumen de la importación. Usa campos de texto para las rutas, como el resto de la app; no añade un plugin de diálogos.

## Alternativas descartadas
- **Copiar `hangar.db` tal cual:** arrastra el historial y los ids locales, y no permite fusionar.
- **Importar sustituyendo todo:** puede borrar sin avisar lo que había en el equipo destino.
- **Actualizar los elementos que ya existen:** decidir qué gana en cada campo complica la importación y sorprende; si hace falta, se borra el elemento y se importa de nuevo.
- **Incluir las llaves y los perfiles en el archivo (cifrados):** la spec los deja fuera a propósito. Habría que gestionar una contraseña del respaldo.
- **`tauri-plugin-dialog` para elegir archivos:** es una dependencia y una capability nuevas, solo por comodidad. Se reconsidera si las rutas escritas a mano resultan incómodas.

## Criterios de aceptación
- Exportar y luego importar en una base vacía reproduce los servidores, las llaves (como referencia), los túneles (desactivados), los repositorios y la configuración.
- Importar dos veces el mismo archivo no duplica nada: la segunda vez todo sale como «omitido».
- El archivo exportado no contiene historial, actividad, contenido de llaves ni credenciales, y tiene permisos 0600.
- Un archivo con otra versión, que no es JSON o que supera 5 MB se rechaza sin cambiar la base.
- Exportar sobre un archivo que ya existe pide confirmación.

## Consecuencias
- Hay dos comandos nuevos que leen y escriben rutas elegidas por el usuario, y una migración nueva. Requiere revisión humana.
- El formato tiene versión: un cambio incompatible sube a `version: 2` y la importación decide qué hacer con la 1.
- ponytail: sin exportación parcial (solo algunos servidores) ni vista previa antes de importar; la fusión sin pisar hace que importar no sea destructivo.

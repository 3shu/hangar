# Registro de llaves `.pem` (Fase 3) — diseño corto

**Por qué:** siguiente casilla del roadmap; spec 7.6 y criterio de la sección 15.

**Objetivo:** inventario de llaves privadas que los servidores usan con `-i <ruta> -o IdentitiesOnly=yes`.

**No objetivos:** `ssh-add --apple-use-keychain` y passphrases (paso de terminal SSH); exportación.

**Anti-objetivos:** que la app lea, guarde o registre el contenido de una llave; borrar un original.

## Enfoques
- **Inventario `keys` + `servers.key_id` (elegido):** una llave de AWS sirve para varios servidores; la spec habla de "eliminar una llave del inventario".
- Columna `identity_file` por servidor: más simple, pero duplica rutas y no permite gestionar la llave sola.

## Diseño
- Migración 2: `keys(id, name UNIQUE, path UNIQUE, imported)` y `servers.key_id REFERENCES keys ON DELETE RESTRICT`.
- Registro: **referencia** (por defecto, guarda la ruta absoluta) o **importación** (copia a `<app_data>/keys/` 0700, archivo 0600; el original no se toca).
- Comprobación (`key_check`, no se guarda): permisos (0600/0400 ok), formato/passphrase con `ssh-keygen -y -P "" -f <ruta>` (la app no abre la llave), carpeta sincronizada por ruta (iCloud `Mobile Documents`, `CloudStorage`, `Dropbox`).
- Permisos amplios: el registro devuelve `NeedsConfirmation`; con `fix_perms` se hace `chmod 0600`.
- Usuario obligatorio en destinos `Host` con llave.
- Borrar una llave usada por un servidor → error. Borrar una importada borra solo la copia (confirmada en la UI).
- UI: sección "Llaves" en el panel de servidores y selector de llave en el formulario.

**Criterio de aceptación:** 0644 se detecta y se ofrece corregir; borrar servidor o llave no toca el original; pruebas con fixtures de `ssh-keygen`.

**Revisión humana:** toca manejo de llaves.

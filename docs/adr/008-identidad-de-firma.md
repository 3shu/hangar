# ADR-008: Identidad de firma

**Estado:** Aceptado (revisado el 2026-12-23, Fase 7). Sustituye a la versión provisional de la Fase 0.

## Contexto
Hangar es de uso personal, en dos Mac del autor y sin publicar (ADR-001). Sin certificado, el enlazador pone una firma ad-hoc cuya identidad es el hash del binario: cambia en cada compilación y Keychain puede volver a pedir permiso para las credenciales de la VPN (R7).

Keychain guarda en cada secreto qué apps pueden leerlo. Solo identifica a una app por su equipo (`teamid:`) si la firma un certificado emitido por Apple; a las demás las identifica por el hash (`cdhash:`). Ver `partitionIdForProcess` en `securityd/src/clientid.cpp`, del código publicado por Apple.

## Decisión
- `pnpm tauri build` firma con un certificado **Apple Development**, gratuito con un Apple ID en Xcode (Personal Team), y con hardened runtime.
- `signingIdentity` es `Apple Development`: `codesign` busca por parte del nombre, así que ni el nombre ni el correo del autor quedan en el repositorio, que es público.
- Sin notarización ni actualizador: en la otra Mac, `git pull` y compilar.

## Alternativas descartadas
- **Certificado propio (autofirmado):** gratis, pero Keychain sigue identificando la app por su hash.
- **Developer ID y notarización:** 99 USD al año; solo compensa si se distribuye la app.
- **Actualizador de Tauri:** exige publicar versiones y custodiar otra clave, para dos equipos.

## Consecuencias
- Compilar el paquete exige tener el certificado; sin él, `pnpm tauri build --no-sign`. El CI no empaqueta y no lo necesita.
- `pnpm tauri dev` sigue con firma ad-hoc: ahí Keychain puede volver a preguntar.
- El certificado caduca al año y se renueva en Xcode (Settings → Accounts → Manage Certificates).
- Si `security find-identity -v -p codesigning` no lo muestra, falta el intermedio «Apple Worldwide Developer Relations» G3, de https://www.apple.com/certificateauthority/.
- Una app copiada a otra Mac llega con cuarentena (ADR-001).
- Si algún día se distribuye Hangar, se revisa este ADR.

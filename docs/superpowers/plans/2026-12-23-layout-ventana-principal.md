# Layout de la ventana principal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Seleccionar un servidor muestra su resumen y su terminal sin perder de vista la lista, las secciones ni lo que está en curso, en ventanas desde 800 × 500 px hasta un monitor de 27".

**Architecture:** `App` guarda la navegación (sección, servidor, pestaña) con reglas puras en `shell/nav.ts` y los datos compartidos en un hook por feature, pasados por props. La terminal queda siempre montada y se oculta con CSS. `ServerPanel` y `VpnBar` se reparten en componentes pequeños y desaparecen. La adaptación es CSS con `@media`.

**Tech Stack:** React 19, TypeScript, CSS, xterm.js. Sin dependencias nuevas y sin cambios en Rust.

**Spec:** `docs/superpowers/specs/2026-12-23-layout-ventana-principal-design.md`

## Global Constraints
- `src-tauri/` y `src/bindings/` no cambian: `git diff --stat main -- src-tauri src/bindings` queda vacío.
- Medidas y colores: los de la spec, como variables CSS en `:root` de `src/styles.css`.
- Diálogos con `<dialog>` y `showModal()`; iconos SVG en línea en `src/features/shell/icons.tsx`; nada de red (CSP).
- Todo texto nuevo va en `src/i18n/en.ts` y `src/i18n/es.ts`. Botones solo con icono: `aria-label` y `title`.
- Contraseña y código se borran del estado tras cada intento. Nunca se registran.
- `Compact`, `Launcher` y `TermWindow` se ven igual que antes.
- Las pruebas son `node --test` sobre módulos `.ts` puros, que importan con extensión `.ts`. Lo visual se comprueba con `pnpm tauri dev`.
- Verificación de CLAUDE.md antes de cada commit. Mensajes en español, `feat(ui): …`, con `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`.
- **Revisión humana:** Task 7 (credenciales y conexión de VPN).
- Tres PR hacia `main`: `feat/layout-base` (Tasks 1–3), `feat/layout-servidor` (4–6), `feat/layout-secciones` (7–9). La app funciona al terminar cada tarea.

## Review Focus
1. Recarga del webview con terminales abiertas: cada pestaña recuerda su servidor, y un `sessionStorage` antiguo o corrupto no rompe el arranque. → Task 3.
2. Falla la VPN nueva tras apagar la anterior: el error se ve, el formulario sigue ahí y no se intenta conectar si la desconexión no terminó. → Task 7.
3. Servidor borrado con su terminal abierta: la pestaña sigue viva y se muestra como local, sin panel. → Task 1.
4. Visitar una sección y volver: mismo servidor y misma pestaña. → Task 1.
5. Un túnel que falla en otro servidor: aparece como error en "En curso", no desaparece. → Task 2.

---

### Task 1: ADR, reglas de navegación y piezas compartidas

**Files:**
- Create: `docs/adr/020-ventana-principal.md`, `src/features/shell/nav.ts`, `src/features/shell/nav.test.ts`, `src/features/servers/EnvBadge.tsx`
- Modify: `src/features/vpn/policy.ts` y su test; `src/styles.css`; `src/capabilities.test.ts`; los que importan `EnvBadge` (`Compact`, `Workspace`, `ServerPanel`) o repiten el recorte del perfil (`VpnBar`, `Compact`, `Launcher`)

**Interfaces:**
- Produces, en `nav.ts`:
  - `type Section = "repos" | "activity" | "keys" | "settings"`
  - `interface TabRef { id: number; serverId: number | null }`
  - `interface Nav { section: Section | null; serverId: number | null; tabId: number | null }`; `const initialNav: Nav` (todo `null`)
  - `openSection(n: Nav, s: Section): Nav`
  - `selectServer(n: Nav, id: number, tabs: TabRef[]): Nav`
  - `activateTab(n: Nav, tab: TabRef): Nav`
  - `closeTab(n: Nav, id: number, tabs: TabRef[]): Nav` (`tabs` incluye la que se cierra)
  - `currentServer<S extends { id: number }>(n: Nav, servers: S[]): S | null`
- Produces: `EnvBadge({ env })` en su archivo; `profileLabel(id: string): string` en `vpn/policy.ts` (`mi-vpn-1734000000000` → `mi-vpn`).

- [ ] **Step 1: ADR-020**, con el formato del ADR-019 y estas decisiones: navegación en `App` con funciones puras, sin router ni librería de estado; terminal siempre montada (extiende el ADR-003); datos compartidos en un hook por feature; `@media` porque la ventana es el viewport. Descartadas: inspector lateral (opción A), contexto global, container queries.
- [ ] **Step 2: Tests en `nav.test.ts`:**

```ts
const tabs = [{ id: 1, serverId: null }, { id: 2, serverId: 7 }, { id: 3, serverId: 7 }];
const at = (serverId: number | null, tabId: number | null, section: Section | null = null): Nav => ({ section, serverId, tabId });

test("seleccionar un servidor", () => {
  assert.deepEqual(selectServer(at(null, 1), 7, tabs), at(7, 3)); // la última abierta
  assert.deepEqual(selectServer(at(7, 2), 7, tabs), at(7, 2)); // no cambia si ya es suya
  assert.deepEqual(selectServer(at(7, 2), 9, tabs), at(9, null)); // sin terminal
  assert.deepEqual(selectServer(at(7, 2, "repos"), 7, tabs), at(7, 2)); // sale de la sección
});
test("abrir una sección conserva servidor y pestaña", () => {
  assert.deepEqual(openSection(at(7, 2), "settings"), at(7, 2, "settings"));
});
test("la pestaña activa decide el servidor", () => {
  assert.deepEqual(activateTab(at(7, 2, "keys"), tabs[0]), at(null, 1));
  assert.deepEqual(activateTab(at(null, 1), tabs[1]), at(7, 2));
});
test("cerrar pestañas", () => {
  assert.deepEqual(closeTab(at(7, 3), 3, tabs), at(7, 2));
  assert.deepEqual(closeTab(at(7, 2), 2, tabs.slice(0, 2)), at(7, null));
  assert.deepEqual(closeTab(at(null, 1), 1, tabs), at(7, 3));
  assert.deepEqual(closeTab(at(null, 1), 1, tabs.slice(0, 1)), at(null, null));
  assert.deepEqual(closeTab(at(7, 2), 1, tabs), at(7, 2)); // cerrar otra no mueve nada
});
test("servidor borrado con su pestaña abierta", () => {
  assert.equal(currentServer(at(7, 2), [{ id: 9 }]), null);
});
```

  En `policy.test.ts`: `profileLabel("mi-vpn-1734000000000") === "mi-vpn"` y `profileLabel("corp") === "corp"`.
- [ ] **Step 3:** `pnpm test` → FAIL (no existe `nav.ts`).
- [ ] **Step 4:** Implementar `nav.ts` y `profileLabel`; mover `EnvBadge`; quitar `CUT` de `capabilities.test.ts`, que ya no hace falta.
- [ ] **Step 5:** Añadir a `:root` las variables de color y `--side: 224px`. Sin usarlas todavía.
- [ ] **Step 6:** `pnpm test` → PASS. Verificación completa y commit `feat(ui): reglas de navegación de la ventana principal`.

### Task 2: Datos compartidos y "En curso"

**Files:**
- Create: `src/features/servers/useServers.ts`, `src/features/vpn/useVpn.ts`, `src/features/tunnels/useTunnels.ts`, `src/features/transfers/useTransfers.ts`, `src/features/shell/running.ts`, `src/features/shell/running.test.ts`
- Modify: `TunnelSection.tsx`, `TransferSection.tsx`, `ServerPanel.tsx`, `App.tsx`

**Interfaces:**
- Produces (cada hook se llama una sola vez, en `App`; `refresh: () => Promise<void>` y `error: string | null` en todos):
  - `useServers(): { servers: Server_Serialize[]; keys: Key[]; loaded: boolean; refresh; error }`
  - `useVpn(): { status: VpnStatus_Serialize; profiles: string[]; refresh; error }`
  - `useTunnels(): { tunnels: TunnelView_Serialize[]; refresh; error }`, de todos los servidores
  - `useTransfers(): { transfers: Transfer_Serialize[]; progress: Map<number, Progress>; refresh; error }`, de todos los servidores
- Produces, en `running.ts`:
  - `interface RunningItem { key: string; kind: "tunnel" | "transfer"; serverId: number; server: string; tone: "on" | "busy" | "error"; port?: number; attempt?: number; percent?: number }`
  - `runningItems(servers, tunnels, transfers, progress): RunningItem[]`
  - `affectedServers(servers, activeProfile: string | null, items: RunningItem[], tabs: TabRef[]): string[]`

- [ ] **Step 1: Tests en `running.test.ts`** con tres servidores: `api` (id 1, VPN `corp-1`), `web` (id 2, `corp-1`), `db` (id 3, sin VPN).
  - `tono_por_estado`: `active` → `on`; `starting` y `retrying` → `busy`, este con `attempt`; `failed` → `error`; `stopped` no aparece.
  - `transferencias`: solo las `running`, con `percent` del progreso, o 0 si aún no llegó.
  - `orden`: túneles antes que transferencias, cada grupo en el orden recibido.
  - `servidor_desconocido`: un túnel cuyo `serverId` no está en la lista se omite.
  - `afectados`: con `corp-1` activa, túnel activo en `api`, pestaña abierta en `web` y en `db` → `["api", "web"]`, sin repetir; perfil `null` → `[]`; un túnel `failed` no cuenta.
- [ ] **Step 2:** `pnpm test` → FAIL.
- [ ] **Step 3:** Implementar `running.ts` y los hooks, moviendo la carga y los eventos que hoy están en cada sección. `useTunnels` conserva `withLatest`, y `useServers`, `useVpn` y `useTunnels` escuchan `DATA_CHANGED`.
- [ ] **Step 4:** `TunnelSection` y `TransferSection` reciben la lista y `refresh` por props y filtran por `serverId`.
- [ ] **Step 5:** `pnpm test` → PASS. En la app: iniciar un túnel y una transferencia, cambiar de servidor y volver; estados y progreso siguen correctos.
- [ ] **Step 6:** Verificación completa y commit `feat(ui): estado compartido de túneles, transferencias y VPN`.

### Task 3: Pestañas que conocen su servidor

**Files:**
- Create: `src/features/terminal/tabs.ts`, `src/features/terminal/tabs.test.ts`
- Modify: `src/features/terminal/Workspace.tsx`, `src/App.tsx`

**Interfaces:**
- Consumes: `Nav`, `TabRef`, `activateTab`, `closeTab` (Task 1).
- Produces:
  - `interface SavedTab { id: number; serverId: number | null; label?: string; env?: Environment }`
  - `parseTabs(raw: string | null): SavedTab[]`
  - `TerminalWorkspace({ nav, setNav, onTabs, hidden, autoOpen })`, con `onTabs: (tabs: TabRef[]) => void`, `hidden: boolean` y `autoOpen: boolean`. La pestaña activa es `nav.tabId`; deja de tener estado propio.

- [ ] **Step 1: Tests de `parseTabs`:**

```ts
assert.deepEqual(parseTabs(null), []);
assert.deepEqual(parseTabs("no es json"), []);
assert.deepEqual(parseTabs('{"id":1}'), []);
assert.deepEqual(parseTabs("[4,5]"), [{ id: 4, serverId: null }, { id: 5, serverId: null }]); // formato anterior
assert.deepEqual(parseTabs('[{"id":4,"serverId":7,"label":"api","env":"production"},{"serverId":1}]'), [
  { id: 4, serverId: 7, label: "api", env: "production" },
]);
```

- [ ] **Step 2:** `pnpm test` → FAIL. Implementar `parseTabs` → PASS.
- [ ] **Step 3:** `Workspace` guarda `SavedTab[]` en `hangar.terminals`, restaura etiqueta, ambiente y servidor, y avisa con `onTabs` al cambiar la lista. Al abrir una pestaña llama a `activateTab`; al cerrarla, a `closeTab`.
- [ ] **Step 4:** `hidden` aplica `display: none` a la raíz sin desmontarla. Al volver a mostrarse, `refit()` y `focus()` en la activa. `autoOpen` decide si se abre una terminal local cuando no hay nada que restaurar (hoy, siempre `true`).
- [ ] **Step 5:** En la app: abrir una SSH y una local, recargar el webview (clic derecho, Reload); vuelven las dos con nombre, ambiente y salida.
- [ ] **Step 6:** Verificación completa y commit `feat(terminal): las pestañas recuerdan su servidor`.

### Task 4: Editar e importar en diálogos

**Files:**
- Create: `src/features/shell/Dialog.tsx`, `src/features/servers/ServerDialog.tsx`, `src/features/servers/ImportDialog.tsx`
- Modify: `src/features/servers/ServerPanel.tsx`, `src/styles.css`, i18n

**Interfaces:**
- Produces:
  - `Dialog({ title, onClose, children })`: `<dialog>` de 600 px, `max-width: calc(100vw - 32px)`, `max-height: calc(100vh - 32px)` con scroll; Escape llama a `onClose`; el foco vuelve a quien lo abrió.
  - `ServerDialog({ server, keys, profiles, onSaved, onDeleted, onClose })`, con `server: Server_Serialize | null` (`null` = alta), `onSaved: (s: Server_Serialize) => void`.
  - `ImportDialog({ onDone, onClose })`.
- i18n: `serverEdit: (n) => "Edit " + n` / `"Editar " + n`; `serverConnectUsing: "Connect using"` / `"Conectar mediante"`.

- [ ] **Step 1:** Mover el formulario, `KeyForm` incrustado, guardar, borrar con confirmación e importar desde `ServerPanel`, sin cambiar su lógica. Campos en el orden de la maqueta B2. Conservar: no se puede guardar con el alta de llave abierta, y los errores se ven dentro del diálogo.
- [ ] **Step 2:** `ServerPanel` queda con la lista, el detalle de solo lectura y un botón Editar que abre el diálogo.
- [ ] **Step 3:** En la app: crear, editar, borrar e importar; puerto `70000` muestra `serverBadPort` sin cerrar; Escape cierra sin guardar; Tab no sale del diálogo.
- [ ] **Step 4:** Verificación completa y commit `feat(servers): editar e importar servidores en un diálogo`.

### Task 5: Cabecera y panel inferior del servidor

**Files:**
- Create: `src/features/servers/ServerHeader.tsx`, `ReachBanner.tsx`, `ServerSummary.tsx`, `ConnectionPane.tsx` (en `src/features/servers/`), `src/features/shell/BottomPanel.tsx`
- Modify: `App.tsx`, `ServerPanel.tsx`, `TunnelSection.tsx`, `TransferSection.tsx`, `terminal/Workspace.tsx`, `terminal/session.ts`, `styles.css`, i18n

**Interfaces:**
- Consumes: `currentServer`, `profileLabel`, `vpnPolicy`, `ServerDialog`, hooks de Task 2.
- Produces:
  - `ServerHeader({ server, policy, localLabel, onCheck, checking, onEdit, onOpenTerminal })`; con `server === null` muestra `localLabel` y "Este Mac".
  - `ReachBanner({ result, onOpenTerminal })`, con `result: ReachResult_Serialize`.
  - `ServerSummary({ server, onOpenTerminal })`: el área cuando no hay terminal.
  - `type PanelTab = "tunnels" | "transfers" | "connection" | "notes"`
  - `BottomPanel({ server, tab, onTab, tunnels, transfers })`, con los objetos de los hooks. `App` guarda `tab`.
- i18n: `thisMac: "This Mac"` / `"Este Mac"`; `serverNoTerminal: (n) => "No terminal open on " + n` / `"Sin terminal abierta en " + n`; `connection: "Connection"` / `"Conexión"`; `panelExpand`, `panelCollapse`: `"Expand panel"`, `"Collapse panel"` / `"Desplegar panel"`, `"Plegar panel"`; `moreActions: "More actions"` / `"Más acciones"`; `serverHostKeyDanger: "Danger: the host key changed"` / `"Peligro: la llave del host cambió"`; `serverHostKeyDangerHint: "Someone may be impersonating this server. Check known_hosts before you connect."` / `"Alguien puede estar suplantando este servidor. Revisa known_hosts antes de conectar."`

- [ ] **Step 1:** Área principal: cabecera, `ReachBanner`, `Workspace`, `BottomPanel`. La cabecera va encima de las pestañas y `ServerSummary` ocupa el sitio de la terminal cuando `nav.tabId === null`.
- [ ] **Step 2:** `BottomPanel` monta los cuatro paneles a la vez y oculta con CSS los inactivos, para no duplicar formularios ni perder lo escrito. Va con `key={server.id}`. `data-panel="auto" | "open" | "closed"`, con `auto` por defecto, para que el CSS decida según la altura.
- [ ] **Step 3:** El resultado de Comprobar sigue atado al id (`reachOf`), en `App`. Conservar "abrir terminal para verificar" en `hostKeyUnknown`. `hostKeyChanged` usa `role="alert"`, fondo `#ffb3a6` y texto `#2a0d08`.
- [ ] **Step 4:** `ConnectionPane` muestra host o alias, usuario, puerto, llave y la configuración efectiva a petición. Notas es de solo lectura; se editan en el diálogo.
- [ ] **Step 5:** Franja de ambiente de 22 px con texto en lugar de la sombra interior. Fondo de xterm `#111214` (`theme.background`) en `session.ts`; en `TermWindow`, el mismo fondo.
- [ ] **Step 6:** En la app: B1, B10–B16. Comprobar en un servidor y cambiar a otro antes de que responda: el resultado no aparece en el segundo. Transferir a Production pide confirmación.
- [ ] **Step 7:** Verificación completa y commit `feat(servers): cabecera y panel inferior del servidor`.

### Task 6: Barra lateral y secciones

**Files:**
- Create: `src/features/shell/Sidebar.tsx`, `src/features/shell/RunningNow.tsx`, `src/features/shell/icons.tsx`, `src/features/servers/ServerList.tsx`
- Delete: `src/features/servers/ServerPanel.tsx`
- Modify: `App.tsx`, `styles.css`, i18n

**Interfaces:**
- Consumes: `runningItems`, `selectServer`, `openSection`, `ServerDialog`, `ImportDialog`.
- Produces: `Sidebar({ nav, onSection, children })`; `ServerList({ servers, selectedId, onSelect, onOpenTerminal, onAdd, onImport })`; `RunningNow({ vpn, items, onItem, onVpn })`, con `onVpn: () => void` (en esta tarea desconecta; en Task 7 también conecta).
- i18n: `running: "Running now"` / `"En curso"`; `settings: "Settings"` / `"Ajustes"`; `runningTotals: (tu, tr) => …` con plurales, p. ej. `"2 tunnels, 1 transfer"` / `"2 túneles, 1 transferencia"`; `runningNone: "No tunnels or transfers"` / `"Sin túneles ni transferencias"`; `runningTunnel: (s, port) => s + " tunnel, " + port` / `"túnel de " + s + ", " + port`; `runningUpload` y `runningDownload: (s, pct)`.

- [ ] **Step 1:** Fila de servidor: botón de selección con `aria-current` y, al lado (no dentro), botón de terminal. Nombre con elipsis y `title`. Solo la lista tiene `overflow-y: auto`.
- [ ] **Step 2:** `RunningNow` renderiza la lista completa y el total; el CSS muestra una u otro según la altura. Punto `on`, anillo `busy`, triángulo `error`, con texto.
- [ ] **Step 3:** Pulsar un elemento llama a `selectServer` y fija el `PanelTab` en `tunnels` o `transfers`.
- [ ] **Step 4:** Las secciones muestran de momento `RepoPanel`, `ActivityPanel`, `KeyPanel` y, en Ajustes, `ShortcutSetting` y `ConfigSection`. `TerminalWorkspace` recibe `hidden={nav.section !== null}`. La barra de VPN sigue arriba hasta Task 7.
- [ ] **Step 5:** En la app, con 30 servidores importados de un `~/.ssh/config` de prueba (nunca el real): la lista hace scroll, y "En curso" y las secciones no se mueven. Dejar `top` corriendo, visitar las cuatro secciones y volver: sigue vivo y con el tamaño correcto.
- [ ] **Step 6:** Verificación completa y commit `feat(ui): barra lateral con servidores, en curso y secciones`.

### Task 7: VPN en su sitio ⚠️ revisión humana

**Files:**
- Create: `src/features/vpn/switch.ts`, `src/features/vpn/switch.test.ts`, `src/features/vpn/VpnForm.tsx`, `src/features/vpn/VpnProfiles.tsx`
- Delete: `src/features/vpn/VpnBar.tsx`
- Modify: `App.tsx`, `ServerSummary.tsx`, `ServerHeader.tsx`, `RunningNow.tsx`, `styles.css`, i18n

**Interfaces:**
- Consumes: `affectedServers`, `profileLabel`, `useVpn`, `Dialog`.
- Produces:
  - `interface Credentials { user: string; password: string; otp: string; remember: boolean }`
  - `interface VpnIo { disconnectAndWait(): Promise<void>; connect(id: string, c: Credentials): Promise<void> }`
  - `switchVpn(required: string, active: string | null, c: Credentials, io: VpnIo): Promise<void>`
  - `const vpnIo: VpnIo` con los comandos reales; `disconnectAndWait` se mueve desde `ServerPanel` con su límite de 15 s.
  - `VpnForm({ profiles, fixed, active, affected, onDone, onCancel })`; `fixed: string | null` es el perfil que exige el servidor; sin él, se elige en un `<select>`.
  - `VpnProfiles({ vpn, pendingDrop, onDropHandled })`: importar, confirmar scripts, migrar credenciales a Keychain, olvidar y borrar.
- i18n: `vpnConnectTitle: "Connect a VPN"` / `"Conectar una VPN"`; `vpnSwitchTitle: (p) => "Switch to " + p` / `"Cambiar a " + p`; `vpnSwitchButton: (a) => "Disconnect " + a + " and switch"` / `"Desconectar " + a + " y cambiar"`; `vpnOnlyOne: "Only one VPN can run at a time."` / `"Solo puede haber una VPN activa."`; `vpnAffected: (a, names) => …` / `"Se desconectará " + a + ", que ahora usan: " + names`.

- [ ] **Step 1: Tests en `switch.test.ts`** con un `VpnIo` falso que anota las llamadas:
  - `orden`: con `active = "a-1"` → `["disconnect", "connect b-2"]`; con `null` → `["connect b-2"]`.
  - `desconexion_fallida`: `disconnectAndWait` rechaza → `switchVpn` rechaza y no hay `connect`.
  - `conexion_fallida`: `connect` rechaza → el error llega al llamador.
- [ ] **Step 2:** `pnpm test` → FAIL. Implementar → PASS.
- [ ] **Step 3:** `VpnForm`: si `vpnHasCredentials(perfil)`, solo pide el código. `connect` pasa `remember && !!password`, y las cadenas vacías como `null`, igual que `VpnBar`. Contraseña y código se vacían al terminar, haya error o no. El error se queda en el formulario.
- [ ] **Step 4:** Puntos de entrada: `ServerSummary` lo muestra en el área si `vpnPolicy` da `switch`; con terminal abierta, el estado de VPN de la cabecera es un botón que lo abre en `Dialog`; "Conectar" en "En curso" lo abre sin `fixed`. `pending` y `missing` conservan sus avisos actuales.
- [ ] **Step 5:** `App` escucha `dragDrop`: con un `.ovpn`, abre Ajustes y pasa la ruta en `pendingDrop`. `VpnProfiles` va primero en Ajustes. Un perfil en uso no ofrece Borrar.
- [ ] **Step 6:** Borrar `VpnBar` y sus estilos y claves i18n sin uso.
- [ ] **Step 7:** En la app, con perfiles propios y sin mostrar su contenido: conectar con y sin credenciales guardadas, código incorrecto, cancelar Touch ID, cambiar de VPN con un túnel activo, y soltar un `.ovpn` desde Repositorios.
- [ ] **Step 8:** Verificación completa y commit `feat(vpn): conectar y cambiar de VPN desde el servidor y la barra lateral`.

### Task 8: Repositorios, Llaves y Actividad a pantalla completa

**Files:**
- Create: `src/features/shell/SplitView.tsx`
- Rename: `RepoPanel.tsx` → `RepoView.tsx`, `KeyPanel.tsx` → `KeyView.tsx`, `ActivityPanel.tsx` → `ActivityView.tsx`
- Modify: `App.tsx`, `styles.css`, i18n

**Interfaces:**
- Produces: `SplitView({ title, actions, list, children })`, con cabecera de 60 px, lista de ancho `--list` y detalle; cada columna con su scroll.
- i18n: `repoUpstream: "Upstream"` / `"Rama remota"`; `repoBranch: "Branch"` / `"Rama"`; `repoAhead: "Ahead"` / `"Por delante"`; `repoBehind: "Behind"` / `"Por detrás"`; `repoChanged: "Changed files"` / `"Archivos cambiados"`; `repoUntracked: "Untracked files"` / `"Archivos sin seguimiento"`; `repoConflicts: "Conflicts"` / `"Conflictos"`; `activityColumns: { time, module, event, item, detail }`: `Time, Module, Event, Item, Detail` / `Hora, Módulo, Evento, Elemento, Detalle`.

- [ ] **Step 1:** `RepoView` (B4): lista y detalle con los siete datos. Añadir y escanear en `Dialog`. Abrir terminal vuelve al área de trabajo, porque la pestaña nueva llama a `activateTab`. Conservar el estado atado al id.
- [ ] **Step 2:** `KeyView` (B6): igual, con `KeyForm` en `Dialog` para el alta. Conservar `keyDeleteRef` y `keyDeleteCopy`.
- [ ] **Step 3:** `ActivityView` (B5): `<table>` con `<th scope="col">`; los errores llevan triángulo y texto. Sin el campo de retención, que se muda en Task 9: hasta entonces queda debajo de la tabla. Se recarga al abrir la sección.
- [ ] **Step 4:** Borrar `describeStatus` y su test si ya nadie los usa.
- [ ] **Step 5:** En la app: las tres vistas vacías y con datos; un repositorio con conflicto; una llave de prueba creada con `ssh-keygen` y permisos `0644`.
- [ ] **Step 6:** Verificación completa y commit `feat(ui): repositorios, llaves y actividad a pantalla completa`.

### Task 9: Ajustes, primer uso y tamaños de ventana

**Files:**
- Create: `src/features/shell/SettingsView.tsx`, `src/features/shell/FirstRun.tsx`
- Modify: `App.tsx`, `ActivityView.tsx`, `ConfigSection.tsx`, `ShortcutSetting.tsx`, `styles.css`, i18n, `hangar-spec-v2.md` (sección 13: marcar el rediseño en la Fase 7)

**Interfaces:**
- Consumes: `VpnProfiles`, `ImportDialog`, `ServerDialog`, `useServers().loaded`.
- Produces: `SettingsView({ vpn, pendingDrop, onDropHandled })`; `FirstRun({ onImport, onAdd, onSection, onTerminal })`.
- i18n: `firstRunTitle: "Add your first server"` / `"Añade tu primer servidor"`; `firstRunHint: "Import the hosts you already have, or enter one by hand."` / `"Importa los hosts que ya tienes o escribe uno a mano."`; `activityHistory: "Activity history"` / `"Historial de actividad"`; `configHint: "Move servers, keys, tunnels and repositories to another Mac."` / `"Lleva servidores, llaves, túneles y repositorios a otro Mac."`

- [ ] **Step 1:** `SettingsView` (B7): perfiles VPN, atajo, retención y archivo de configuración. La retención sale de `ActivityView`.
- [ ] **Step 2:** `FirstRun` (B8) si `loaded`, no hay servidores ni pestañas y `nav.section === null`. `autoOpen` pasa a ser `servers.length > 0`, y `TerminalWorkspace` espera a `loaded` antes de restaurar.
- [ ] **Step 3:** Reglas `@media` de la spec: `(max-width: 960px)`, `(min-width: 1600px)` y `(max-height: 600px)`. A partir de 1600 px, `BottomPanel` oculta su `tablist` y muestra todos los paneles con su título, con Notas bajo Conexión.
- [ ] **Step 4:** Borrar de `styles.css` las clases que ya nadie usa (`.side`, `.servers`, `.vpn-bar` y las que dependían de ellas). `Compact`, `Launcher` y `TermWindow` se ven igual que en `main`.
- [ ] **Step 5:** Comprobar en la app, en inglés y en español:

| Ventana | Se espera |
|---|---|
| 2560 × 1415 y 1728 × 1085 | barra de 280 px, panel en tres columnas |
| 1280 × 1415 y 1100 × 720 | barra de 224 px, panel con pestañas, ≥ 80 columnas de terminal |
| 864 × 1085 | barra de 200 px, menú "…" |
| 800 × 500 | panel plegado, totales en "En curso", nada cortado |

  En cada una: ningún texto partido ni encimado, y al cambiar de tamaño `tput cols` da el valor nuevo.
- [ ] **Step 6:** Recorrer la app solo con teclado: foco siempre visible y todas las acciones alcanzables.
- [ ] **Step 7:** Repasar la lista "The design works if" del brief, punto por punto, y anotar el resultado en el PR.
- [ ] **Step 8:** Verificación completa, `git diff --stat main -- src-tauri src/bindings` vacío y commit `feat(ui): ajustes, primer uso y tamaños de ventana`.

# ADR-020: Estructura de la ventana principal

**Estado:** Aceptado (Fase 7, 2026-12-23). Extiende el ADR-003.

## Contexto
Todas las funciones comparten una barra de 220 px. Seleccionar un servidor abre su formulario dentro de ella y desplaza la lista, y lo que corre en otros servidores no se ve.

## Decisión
1. **Barra lateral, área de servidor y secciones.** La cabecera y el panel inferior siguen a la terminal activa. Diseño: `docs/superpowers/specs/2026-12-23-layout-ventana-principal-design.md`.
2. **La navegación vive en `App`** como un objeto `Nav`, con reglas puras y probadas en `shell/nav.ts`. Sin router ni librería de estado.
3. **La terminal queda siempre montada.** Abrir una sección la oculta con CSS; las sesiones no se enteran.
4. **Un hook por feature para los datos compartidos**, llamado una vez en `App` y pasado por props.
5. **Tamaños con `@media`:** la ventana es el viewport.

## Alternativas descartadas
- **Inspector a la derecha de la terminal:** la deja en unas 80 columnas a 1100 px.
- **Contexto global o librería de estado:** hay un solo consumidor, `App`.
- **Container queries:** no aportan nada si el contenedor es la ventana.

## Consecuencias
- Un componente nuevo que necesite túneles, transferencias, servidores o VPN los recibe por props; no los vuelve a cargar.
- El estado de una pestaña guardado en `sessionStorage` incluye su servidor.

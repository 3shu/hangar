# Layout de la ventana principal (opción B): diseño

Maquetas: https://claude.ai/artifact/Rmdm2TgerfWviVYri9A8b9 (privado; B1–B17, tamaños y hoja Spec). Este documento manda si difieren.

## Problema
Cuatro paneles se reparten una barra de 220 px. Seleccionar un servidor abre su formulario dentro de uno de ellos y desplaza la lista. Los túneles y transferencias de otros servidores no se ven.

## Estructura
- **Barra lateral:** lista de servidores (lo único que hace scroll en ella), "En curso" y secciones: Repositorios, Actividad, Llaves, Ajustes.
- **Área de servidor:** cabecera, pestañas de terminal, franja de ambiente, terminal y panel inferior (Túneles, Transferencias, Conexión, Notas).
- **Secciones:** ocupan el área principal. La terminal se oculta, no se desmonta (ADR-003).

## Reglas
1. Cabecera, panel y servidor seleccionado siguen a la pestaña activa.
2. Seleccionar un servidor con terminal abierta activa su pestaña. Sin terminal, el área muestra su resumen con "Abrir terminal".
3. Una pestaña local muestra su nombre y "Este Mac", sin panel inferior.
4. Cerrar una pestaña pasa a otra del mismo servidor; si no hay, queda el servidor seleccionado sin terminal. Cerrar una local pasa a la última pestaña abierta.
5. Editar y crear servidores ocurre en un `<dialog>` modal. Seleccionar nunca abre el formulario.
6. "En curso" muestra la VPN y todos los túneles no detenidos y transferencias activas, de cualquier servidor. Pulsar un elemento selecciona su servidor y abre su pestaña del panel.
7. Si el servidor requiere otra VPN, el aviso nombra los servidores con túnel, transferencia o terminal que usan la activa. Cambiar exige un clic (spec 7.3). Abrir la terminal nunca se bloquea.
8. Con credenciales en Keychain, el formulario de VPN pide solo el código.
9. El resultado de "Comprobar" aparece bajo la cabecera y solo para su servidor. `hostKeyChanged` se muestra como alerta a todo el ancho.
10. Soltar un `.ovpn` en cualquier vista lo importa y abre Ajustes, donde están sus confirmaciones.
11. Sin servidores y sin pestañas se muestra el primer uso; en ese caso no se abre una terminal sola al arrancar.

## Medidas
| Parte | ≤ 960 px | 961–1599 px | ≥ 1600 px |
|---|---|---|---|
| Barra lateral | 200 px | 224 px | 280 px |
| Cabecera (60 px) | Comprobar y Editar en menú "…"; sin VPN | completa | completa |
| Panel inferior | pestañas | pestañas | tres columnas: Túneles, Transferencias, Conexión + Notas |
| Lista de Repositorios y Llaves | 200 px | 280 px | 360 px |
| Ajustes | ancho completo | ancho completo | máximo 880 px |

- Panel inferior: de 148 a 260 px según su contenido, con scroll propio; plegado, 38 px.
- Alto ≤ 600 px: panel plegado por defecto y, al abrirlo, sobre la terminal; "En curso" muestra VPN y totales; secciones en dos columnas; cabecera de 48 px.
- Pestañas 36 px, franja de ambiente 22 px con texto, filas de servidor 34 px, controles 30 px (26 px en el panel).
- Espacios: 4, 8, 12, 16, 24, 32 px. Radios: 6 px controles, 3 px insignias.
- Texto: títulos 17/22 peso 650, cuerpo 13/18, etiquetas 12/18, insignias 11/16. La terminal conserva sus 13 px actuales.

## Color
Ventana `#1b1c1f`, barra y panel `#222327`, diálogo `#26272c`, terminal `#111214`, fila seleccionada `#3a3c42`, hover `#2c2d32`, botón `#35373d`, divisor `#34363b`, borde de campo `#5a5d65`, botón principal `#ececef` con texto `#17181a`, texto `#e6e6e8`, texto secundario `#b4b6bd`, activo `#5cc98a`, error y borrar `#ffb3a6`, foco `#f2f2f4`.
Ambientes: Development `#2b567d`, Staging `#74560f`, Production `#8f2626`, siempre insignia rellena con texto. Los estados usan punto, anillo o triángulo con texto, nunca insignia.

## Fuera de alcance
Ventana de la barra de menú, launcher, ventana `term-*`, tema claro, redimensionar el panel a mano y cambios en Rust.

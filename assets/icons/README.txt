Quetzal UI Icons (Pixel 16x16 & Line 24x24)
===========================================

Quetzal permite elegir entre dos estilos visuales de iconos, por lo que cada icono
existe con el mismo nombre exacto en ambas carpetas (122 SVGs en cada una):

1. Estilo PIXEL — `assets/icons/` (16x16)
   - Rejilla 16x16 px (`viewBox="0 0 16 16"`, `width="16"`, `height="16"`).
   - Solo elementos `<rect>` con coordenadas enteras, `shape-rendering="crispEdges"`,
     relleno blanco `#fff` (la app los tiñe con `text_color`). Sin trazos, curvas,
     opacidad ni degradados.
   - Margen exterior de 1 px (`x` y `y` en `1..14`) y peso visual equivalente al set
     pixel-art de Dronte y motion-kit (`mk_icons/assets/icons`).

2. Estilo LINE (stroke) — `assets/icons-stroke/` (24x24)
   - Lienzo 24x24 (`viewBox="0 0 24 24"`, `width="24"`, `height="24"`).
   - `fill="none"`, `stroke="#fff"`, `stroke-width="1.75"`, `stroke-linecap="round"`,
     `stroke-linejoin="round"`.
   - Margen exterior aproximado de 3 px (geometría en `~3..21`).
   - Sin degradados, sin opacidad, sin elementos `<text>` ni bloques `<style>`.
   - Alineado con el set de línea de motion-kit (`mk_icons/assets/icons-stroke`).

Validación y hoja de contactos:
- Ejecutar `python assets/icons/preview.py` para validar ambos directorios (XML,
  cabeceras, reglas de estilo, paridad de nombres) y generar `assets/icons-preview.png`
  mostrando ambos estilos lado a lado a 16 px y 24 px (con ampliación 2x) sobre
  fondo oscuro y claro.


Iconos reutilizados de motion-kit (mk_icons) — NO duplicados aquí
-----------------------------------------------------------------
Revisada la librería `motion-kit-gpui/crates/mk_icons/assets/icons/` (95 variantes
de `mk_icons::Icon` + iconos `file-*`):

1. note
   - Ya existe en motion-kit: `mk_icons::Icon::Note` (`icons/note.svg`, `icons-stroke/note.svg`).
   - Representa: nota estándar del vault.

2. graph-node
   - Ya existe en motion-kit: `mk_icons::Icon::Node` (`icons/node.svg`, `icons-stroke/node.svg`).
   - Representa: un nodo individual del grafo de conocimiento (círculo con punto central).

3. tag
   - Ya existe en motion-kit: `mk_icons::Icon::Tag` (`icons/tag.svg`, `icons-stroke/tag.svg`).
   - Representa: etiqueta (`#tag`) de front-matter o contenido de una nota.


Catálogo completo de iconos Quetzal (122 SVGs por estilo)
---------------------------------------------------------

Bóveda y notas (7):
- vault.svg             Bóveda de notas (caja fuerte con dial central, bisagras y patas).
- note-memory.svg       Nota de memoria para agentes (`type: memory`): página doblada con destello de 4 puntas.
- note-txt.svg          Nota en texto plano (`.txt`): página doblada con distintivo `TXT` en trazos/rectángulos.
- daily-note.svg        Nota diaria: hoja de calendario con marca del día actual, líneas y esquina doblada.
- folder-mounted.svg    Carpeta de proyecto montada externamente: carpeta con flecha curva de montaje/enlace.
- project.svg           Proyecto (nodo de proyecto y agrupación en barra lateral): maletín minimalista con cierre.
- attachment.svg        Archivo adjunto no Markdown/TXT dentro de la bóveda: clip vertical continuo.

Grafo y enlaces (6):
- graph.svg             Grafo de nodos: 4 nodos unidos por 4 aristas con amplio aire.
- focus-node.svg        Enfocar cámara en un nodo del grafo: 4 escuadras de encuadre alrededor de un nodo.
- backlinks.svg         Enlaces entrantes (backlinks): nota con flecha de retorno apuntando hacia ella.
- wikilink.svg          Enlace interno wiki (`[[nota]]`): dobles corchetes cuadrados `[[ ]]`.
- unlinked-mention.svg  Mención sin enlazar: dos mitades separadas de eslabón con marcas de ruptura.
- filter.svg            Filtro de vista/grafo (por tipo, proyecto o tag): embudo clásico.

Ecosistema (4):
- send-to.svg           Enviar contenido a otra app (Selachi composer, Dronte): caja abierta con flecha a la derecha.
- open-in-app.svg       Abrir recurso en su app externa: ventana cuadrada con flecha diagonal arriba-derecha.
- link-dronte.svg       Enlace o nodo virtual hacia Dronte (`dronte://`): perfil del dodo de Dronte.
- link-selachi.svg      Enlace o nodo virtual hacia Selachi (`selachi://`): perfil del tiburón de Selachi.

Tareas y planificación (11):
- task.svg              Tarea abierta: tarjeta/casilla cuadrada redondeada vacía.
- task-done.svg         Tarea completada: tarjeta/casilla con marca de verificación.
- task-blocked.svg      Tarea bloqueada: tarjeta/casilla con símbolo de bloqueo (`⊘`).
- claimed.svg           Tarea tomada por un agente: tarjeta de tarea con destello de agente de 4 puntas.
- board.svg             Tablero Kanban: tres columnas escalonadas de distinta altura.
- plan.svg              Plan de trabajo: documento con pasos verticales conectados.
- document.svg          Documentación de proyecto: manual encuadernado con lomo y páginas (distinto de una nota simple).
- review.svg            Revisión: documento con lupa verificando contenido.
- changes-requested.svg Cambios solicitados: globo de revisión con flecha curva de retorno.
- priority.svg          Prioridad: banderín triangular geométrico sobre mástil.
- due.svg               Fecha límite (deadline): reloj despertador minimalista.

Tablas, plantillas y lienzo (4):
- template.svg          Plantilla reutilizable: marco discontinuo con esquema interno de maquetación.
- table-add-row.svg     Añadir fila a tabla: cuadrícula horizontal con signo `+` debajo.
- table-add-column.svg  Añadir columna a tabla: cuadrícula vertical con signo `+` a la derecha.
- canvas.svg            Lienzo/pizarra espacial: formas geométricas (rectángulo y círculo) unidas por un conector en codo.

Formato y editor (7):
- bold.svg              Negrita: letra `B` trazada geométricamente (sin `<text>`).
- italic.svg            Cursiva: letra `I` inclinada trazada geométricamente (sin `<text>`).
- strikethrough.svg     Tachado: letra `S` cruzada por barra horizontal (sin `<text>`).
- heading.svg           Encabezado: letra `H` trazada geométricamente (sin `<text>`).
- quote.svg             Cita en bloque: comillas dobles geométricas.
- checklist.svg         Lista de verificación: fila marcada y fila con casilla vacía.
- inline-code.svg       Código en línea: corchetes angulares con barra (`</>`).

Pizarra — Herramientas (11):
- tool-select.svg       Selección: cursor flecha de ratón con cola diagonal.
- tool-hand.svg         Desplazar lienzo (pan): mano abierta con palma y dedos.
- shape-rectangle.svg   Forma rectángulo: rectángulo horizontal geométrico.
- shape-diamond.svg     Forma rombo: rombo simétrico a 45°.
- shape-ellipse.svg     Forma elipse: elipse horizontal limpia.
- shape-arrow.svg       Forma flecha: flecha diagonal arriba-derecha.
- shape-line.svg        Forma línea: línea diagonal con nodos en sus extremos.
- tool-pencil.svg       Dibujo libre: lápiz inclinado a 45° con punta y borrador.
- tool-text.svg         Texto: letra `T` trazada geométricamente (sin `<text>`).
- tool-card.svg         Tarjeta de nota: tarjeta horizontal con líneas y marca de enlace.
- tool-eraser.svg       Borrador: goma inclinada sobre línea de apoyo.

Pizarra — Estilo de trazo (2):
- stroke-clean.svg      Trazo limpio/arquitectónico: cuadrado recto y nítido.
- stroke-hand.svg       Trazo a mano alzada: cuadrado con bordes ondulados y esquinas que se cruzan.

Pizarra — Bordes y líneas (8):
- edge-solid.svg        Borde continuo: línea horizontal sólida.
- edge-dashed.svg       Borde discontinuo: línea horizontal de tres guiones.
- edge-dotted.svg       Borde punteado: línea horizontal de cuatro puntos.
- corner-sharp.svg      Esquinas rectas: esquina superior izquierda en ángulo recto con marco discontinuo.
- corner-round.svg      Esquinas redondeadas: esquina superior izquierda con arco amplio y marco discontinuo.
- arrow-straight.svg    Conector recto: flecha horizontal recta desde nodo de origen.
- arrow-curved.svg      Conector curvo: flecha en curva S suave desde nodo de origen.
- arrow-elbow.svg       Conector en codo: flecha ortogonal a 90° desde nodo de origen.

Pizarra — Relleno (5):
- fill-none.svg         Sin relleno: cuadrado con barra diagonal de anulación.
- fill-solid.svg        Relleno sólido: cuadrado lleno equilibrado ópticamente.
- fill-hachure.svg      Relleno rayado (hachure): cuadrado con líneas diagonales paralelas.
- fill-cross-hatch.svg  Relleno entramado (cross-hatch): cuadrado con trama cruzada diagonal.
- fill-zigzag.svg       Relleno en zigzag: cuadrado con trazos continuos en zigzag horizontal.

Pizarra — Capas (4):
- layer-front.svg       Traer al frente: capas superpuestas con flecha hacia arriba hasta tope superior.
- layer-back.svg        Enviar al fondo: capas superpuestas con flecha hacia abajo hasta tope inferior.
- layer-forward.svg     Subir un nivel: capas superpuestas con flecha hacia arriba.
- layer-backward.svg    Bajar un nivel: capas superpuestas con flecha hacia abajo.

Pizarra — Alineación y distribución (8):
- align-left.svg        Alinear a la izquierda: dos barras alineadas al eje vertical izquierdo.
- align-center.svg      Centrar horizontalmente: dos barras centradas sobre eje vertical.
- align-right.svg       Alinear a la derecha: dos barras alineadas al eje vertical derecho.
- align-top.svg         Alinear arriba: dos barras alineadas al eje horizontal superior.
- align-middle.svg      Centrar verticalmente: dos barras centradas sobre eje horizontal.
- align-bottom.svg      Alinear abajo: dos barras alineadas al eje horizontal inferior.
- distribute-horizontal.svg Distribuir horizontalmente: caja centrada entre dos ejes verticales exteriores.
- distribute-vertical.svg   Distribuir verticalmente: caja centrada entre dos ejes horizontales exteriores.

Pizarra — Otros (9):
- undo.svg              Deshacer: flecha curva de retorno hacia la izquierda.
- redo.svg              Rehacer: flecha curva de avance hacia la derecha.
- group.svg             Agrupar: marco discontinuo envolviendo dos formas superpuestas.
- ungroup.svg           Desagrupar: dos formas separadas con línea discontinua de corte entre ellas.
- unlock.svg            Desbloquear: candado abierto con arco levantado.
- fit-all.svg           Encuadrar todo el dibujo: cuatro escuadras enmarcando varias formas del lienzo.
- fit-selection.svg     Encuadrar selección: cuatro escuadras enmarcando un único objeto seleccionado.
- snap-grid.svg         Ajustar a la cuadrícula: rejilla ortogonal con imán en la esquina inferior derecha.
- convert-to-tasks.svg  Convertir a tareas: forma geométrica transformándose mediante flecha en casilla marcada.

Pizarra — Grosor de trazo (3):
- width-thin.svg        Trazo fino: línea horizontal delgada.
- width-bold.svg        Trazo grueso: línea horizontal de grosor medio.
- width-extra-bold.svg  Trazo extra grueso: línea horizontal muy gruesa.

Pizarra — Extremos de flecha (12):
- head-none.svg                 Sin extremo: asta horizontal lisa.
- head-arrow.svg                Flecha abierta: asta horizontal con punta en V a la derecha.
- head-bar.svg                  Barra terminal: asta horizontal con barra vertical en el extremo derecho.
- head-dot.svg                  Punto relleno: asta horizontal terminada en círculo relleno.
- head-circle-outline.svg       Círculo hueco: asta horizontal terminada en círculo sin relleno.
- head-triangle.svg             Triángulo relleno: asta horizontal terminada en triángulo relleno.
- head-triangle-outline.svg     Triángulo hueco: asta horizontal terminada en triángulo sin relleno.
- head-diamond.svg              Rombo relleno: asta horizontal terminada en rombo relleno.
- head-diamond-outline.svg      Rombo hueco: asta horizontal terminada en rombo sin relleno.
- head-crowfoot-one.svg         Pata de gallo «uno» (ER): asta horizontal con barra perpendicular desplazada hacia el interior.
- head-crowfoot-many.svg        Pata de gallo «muchos» (ER): asta horizontal con tridente abierto hacia la derecha.
- head-crowfoot-one-or-many.svg Pata de gallo «uno o muchos» (ER): barra perpendicular seguida de tridente abierto hacia la derecha.

Pizarra — Texto y tipografía (9):
- text-align-left.svg   Alinear texto a la izquierda: cuatro líneas de texto alineadas a la izquierda.
- text-align-center.svg Centrar texto: cuatro líneas de texto centradas horizontalmente.
- text-align-right.svg  Alinear texto a la derecha: cuatro líneas de texto alineadas a la derecha.
- text-top.svg          Texto arriba: líneas de texto situadas en la parte superior de una caja.
- text-middle.svg       Texto centrado verticalmente: líneas de texto centradas dentro de una caja.
- text-bottom.svg       Texto abajo: líneas de texto situadas en la parte inferior de una caja.
- font-hand.svg         Fuente manuscrita: letra `A` orgánica con trazo a mano alzada.
- font-normal.svg       Fuente normal: letra `A` geométrica limpia.
- font-code.svg         Fuente monoespaciada de código: llaves `{ }` geométricas (distinto de `inline-code`).

Pizarra — Color y opacidad (2):
- opacity.svg           Opacidad: gota dividida con la mitad inferior rellena.
- palette.svg           Paleta de colores: paleta de pintor con muestras de color y muesca para el pulgar.

Pizarra — Acciones (10):
- duplicate.svg         Duplicar: dos cuadrados superpuestos con signo `+` en el frontal.
- cut.svg               Cortar: tijeras abiertas con aros a la izquierda y hojas cruzadas.
- paste.svg             Pegar: portapapeles con pinza superior y líneas de contenido.
- link-shape.svg        Enlazar forma: forma geométrica con eslabón de cadena en la esquina inferior derecha.
- flip-horizontal.svg   Voltear horizontalmente: dos triángulos enfrentados (relleno y hueco) separados por eje vertical discontinuo.
- flip-vertical.svg     Voltear verticalmente: dos triángulos enfrentados (relleno y hueco) separados por eje horizontal discontinuo.
- export-image.svg      Exportar imagen: marco de paisaje (montañas y sol) con flecha de exportación arriba-derecha.
- export-svg.svg        Exportar SVG: marco con distintivo `SVG` y flecha de exportación arriba-derecha.
- import.svg            Importar: flecha descendente entrando en una bandeja abierta.
- smart-guides.svg      Guías inteligentes: dos formas (cuadrado y círculo) alineadas con una guía vertical discontinua.

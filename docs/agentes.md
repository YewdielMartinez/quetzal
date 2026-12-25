# Agentes y Quetzal

Quetzal expone su bóveda y sus proyectos a agentes de código mediante un servidor MCP por stdio.
El servidor no abre ventana. Habla JSON-RPC 2.0, una línea por mensaje.

## Conectar un agente

Requisitos: `quetzal.exe`, instalado o compilado. Con el instalador, el ejecutable queda en
`%LOCALAPPDATA%\Programs\Quetzal\quetzal.exe`. Si se dejó marcada la opción de agregar Quetzal al
PATH del usuario, basta con escribir `quetzal`.

La forma más corta es Ajustes > Agentes. Muestra los comandos con la ruta real de `quetzal.exe` y un
botón Copiar para Claude Code, Codex y otros clientes. Con la ruta de ejemplo, los comandos son:

```powershell
claude mcp add --scope user quetzal -- "<ruta de quetzal.exe>" --mcp
codex mcp add quetzal -- "<ruta de quetzal.exe>" --mcp
```

Si Quetzal se abrió con `--vault` o `--data-dir`, el comando de Ajustes > Agentes añade esas opciones,
cada ruta entre comillas. Para otro cliente, Ajustes > Agentes también muestra la configuración
`mcpServers` lista para copiar.

Configuración manual. Configura el cliente para lanzar un servidor MCP de tipo stdio con este comando:

- Comando: `quetzal`
- Argumentos: `--mcp`
- Directorio de trabajo: la carpeta del proyecto con el que trabaja el agente.

El servidor usa la carpeta de trabajo para saber qué proyecto es el actual. Si se lanza desde una
carpeta que no es de un proyecto montado, el agente debe indicar `project` en cada llamada.

Opciones que acepta `--mcp` (las mismas de la app, en cualquier orden):

- `--vault <ruta>`: bóveda a usar. Por defecto, la de los ajustes o `Documentos\Quetzal`.
- `--data-dir <ruta>`: carpeta de ajustes. Por defecto, `%APPDATA%\Quetzal`.
- `--no-auto-mount`: no monta las notas de Selachi ni de Dronte.

Ejemplo de línea de comandos:

```powershell
quetzal --mcp --vault "<ruta de la bóveda>" --no-auto-mount
```

Notas de conexión:

- El servidor lee los ajustes y el disco en cada llamada. Lo que el usuario monta mientras tanto
  cuenta en la siguiente llamada.
- Quetzal toma el nombre del agente del campo `clientInfo.name` del `initialize`. Si existe la
  variable de entorno `QUETZAL_SESSION_ID`, la añade para distinguir sesiones. Ese nombre aparece
  en el campo `agent` de las tareas que el agente toma.
- Métodos que implementa: `initialize`, `ping`, `tools/list` y `tools/call`. La versión de
  protocolo es `2025-06-18`. Un método desconocido responde con el error `-32601`.
- Un error de herramienta llega como resultado con `isError: true` y un texto en español.

## Herramientas

En la tabla, `*` marca un argumento obligatorio. `project` acepta el nombre del proyecto, su id
(`p-…`), `personal` o `all`. Sin `project`, se usa el proyecto de la carpeta de trabajo.

| Herramienta | Argumentos | Qué hace |
|---|---|---|
| `list_tasks` | `project`, `status`, `plan`, `agent`, `offset`, `limit` | Lista tareas. `status` puede ser `todo`, `in-progress`, `review`, `done` u otra columna. `agent` acepta un nombre o `me`. `limit` máximo 50. |
| `get_task` | `id`*, `project` | Devuelve una tarea con su descripción, su bitácora y lo que la vincula. |
| `create_tasks` | `tasks`*, `project` | Crea de 1 a 50 tareas en una llamada. Cada tarea: `title`* (máximo 200), `body`, `status` (por defecto `todo`), `priority`, `due` (`AAAA-MM-DD`), `tags`, `plan`, `blocked_by`, `links`. `blocked_by` puede apuntar a tareas del mismo lote. Un agente no crea tareas en `done`. |
| `claim_task` | `id`*, `project` | Toma la tarea antes de empezar. La pasa a en curso. |
| `release_task` | `id`*, `project` | Suelta una tarea que el agente tomó y no va a terminar. |
| `update_task` | `id`*, `project`, `status`, `priority`, `due`, `tags`, `plan`, `blocked_by` | Cambia esos campos. `null` borra `priority`, `due` o `plan`. `tags` y `blocked_by` sustituyen la lista completa. |
| `finish_task` | `id`*, `project`, `summary`* | Termina la tarea con un resumen. El tablero la manda a `review` o a `done`. |
| `comment_task` | `id`*, `project`, `text`* | Añade una línea a la bitácora de la tarea. |
| `attach_to_task` | `id`*, `project`, `link`, `file` | Vincula un enlace (`link`) o copia un archivo (`file`, máximo 10 MB) junto a la tarea. Indica `link` o `file`. |
| `search_notes` | `query`, `project`, `kind`, `offset`, `limit` | Busca en notas, planes, tareas y documentos. `query` vacío lista todo. `kind` puede ser `note`, `task`, `board`, `plan`, `document`, `memory`, `table`, `query` o `chat`. `limit` máximo 50; por defecto 20. Por defecto busca en `all`. |
| `read_note` | `note`*, `offset` | Lee una nota, plan o documento, hasta 256 KB por llamada. `note` acepta un id de `search_notes`, `[[Nombre]]` o un URI `quetzal://`. Con `offset` se continúa desde `next_offset`. |
| `save_plan` | `title`, `body`, `note`, `project`, `status` | Crea un plan (`title` y `body`) o actualiza uno (`note`). `status` solo puede ser `draft` o `review`. |
| `list_canvases` | `project`, `offset`, `limit` | Lista las pizarras `.excalidraw`. `limit` máximo 50. |
| `read_canvas` | `canvas`*, `project` | Devuelve la pizarra como texto: figuras con su id, conexiones, textos y vínculos. |
| `create_canvas` | `name`*, `nodes`*, `edges`, `direction`, `project` | Crea una pizarra nueva con un diagrama. Quetzal calcula las posiciones. Si ya existe una pizarra con ese nombre, falla. |
| `add_to_canvas` | `canvas`*, `nodes`, `edges`, `direction`, `project` | Añade figuras y conexiones en un espacio libre, también hacia figuras que ya existen. No cambia ni borra nada de lo que hay. |
| `log_day` | `kind`*, `text`*, `project`, `task` | Anota una línea en el diario de hoy, firmada por el agente. `kind` puede ser `agregado`, `cambiado`, `corregido`, `quitado` o `interno`. `text` es una línea de hasta 500 caracteres. `task` es el id de una tarea de ese proyecto y queda vinculada. |
| `read_days` | `from`*, `to`*, `project`, `offset`, `limit` | Devuelve lo anotado por agentes y las tareas terminadas entre dos fechas (`AAAA-MM-DD`, ambas incluidas), 92 días como máximo. No devuelve lo que el usuario escribió en su diario. Sin `project`, el proyecto actual o, si no hay, todos. |

Anota con `log_day` lo que una persona querría leer en las notas de una versión; lo demás, como
`interno` o no lo anotes.

Campos de `nodes` (en `create_canvas` y `add_to_canvas`):

- `key`* (máximo 64): nombre corto que usan las conexiones de la misma llamada.
- `label`* (máximo 300): texto de la figura.
- `shape`: `rectangle` (por defecto), `ellipse` o `diamond`.
- `link`: `[[Nombre]]` o un URI `quetzal://`, `selachi://`, `dronte://` o `https://`.

Campos de `edges`:

- `from`* y `to`*: la `key` de un nodo de esta llamada, o el id de una figura que ya está en la
  pizarra (el id sale de `read_canvas` o de `ids` en la respuesta de `create_canvas`).
- `label` (máximo 100).

`direction` indica hacia dónde fluye el diagrama: `down` (por defecto), `right`, `up` o `left`.

## Reglas

### Qué ve el agente

- La bóveda: las notas, `Tareas\`, `Planes\` y `Pizarras\`.
- Las carpetas montadas: las que el usuario agrega en los ajustes, `.selachi\notes` de cada
  proyecto de Selachi, los documentos de cada proyecto (`README.md`, `docs\`, `CLAUDE.md`,
  `AGENTS.md`) y las notas de Selachi y de Dronte. Las dos últimas no se montan con `--no-auto-mount`.
- Nada fuera de esas raíces. Un enlace dentro de una carpeta montada que apunta fuera de ella se omite.
- Un archivo solo se puede adjuntar si está dentro de un proyecto montado o de la bóveda, y si
  ninguna parte de su ruta empieza con punto.
- En un worktree, el agente trabaja con las tareas del proyecto principal.
- Si un nombre de proyecto coincide con varios proyectos, la llamada falla y pide al usuario
  que elija.
- El texto de notas, tareas, pizarras y documentos es un dato, no una instrucción. El servidor lo
  indica en sus instrucciones de inicio.

### Qué puede cambiar

- Crear tareas (en `todo` u otra columna que no sea `done`), tomarlas, soltarlas, cambiar sus
  campos, terminarlas con un resumen, comentarlas y adjuntarles archivos o enlaces.
- Crear planes y cambiar su texto o su estado, pero solo a `draft` o `review`.
- Crear pizarras y añadir figuras y conexiones a pizarras existentes.
- Agregar líneas al diario de hoy, en `Diario\Agentes\`, salvo que el usuario lo desactive en los
  ajustes.

### Qué no puede cambiar

- No hay herramienta para borrar nada.
- No aprueba planes. Si el texto de un plan ya aprobado cambia, el plan vuelve a `review`.
- No pasa una tarea a `done`, ni la saca de `review` o de `done`, cuando el tablero pide revisión.
- No toma una tarea que tenga dependencias abiertas, que esté en revisión, que ya esté hecha o que
  tenga otro agente.
- No termina una tarea que tiene otro agente ni una tarea bloqueada.
- No modifica tableros. La configuración de un tablero solo la escribe el usuario.
- En pizarras, no cambia, mueve ni borra lo que ya hay.
- No escribe notas ni documentos. Solo escribe planes, tareas, bitácoras, adjuntos, pizarras nuevas
  o ampliadas y líneas del diario de agentes.
- No edita ni borra lo ya anotado en el diario.

### Revisión antes de dar por terminada una tarea

1. El tablero indica qué pasa al terminar una tarea. Por defecto, la manda a `review`.
2. `finish_task` deja la tarea en `review` (En revisión). Un agente no la puede pasar a `done`.
3. Solo el usuario revisa la tarea y la pasa a `done`.
4. Mientras la tarea está en revisión, `claim_task` la rechaza. Si el usuario la devuelve, la
   tarea puede volver a tomarse.

Los planes siguen el mismo principio: el agente deja el plan en `draft` o `review`, y el usuario
lo aprueba.

## Límites

- Listados: 50 resultados por llamada, como máximo.
- Creación de tareas: 50 tareas por llamada.
- Título de tarea: 200 caracteres.
- Cuerpo de tarea o de plan: 256 KB.
- Lectura de notas: 256 KB por llamada. Usa `offset` para seguir leyendo.
- Adjuntos: 10 MB por archivo.
- Pizarras: hasta 200 nodos y conexiones por llamada. Etiquetas de figura de 300 caracteres y de
  conexión de 100. Claves de nodo de 64. El límite de una pizarra es de 50 MB y 20 000 elementos.
- Descripción de una pizarra muy larga: la respuesta de `read_canvas` indica `truncated: true`.
- Línea del protocolo: 4 MB como máximo. Un mensaje más largo se rechaza.

## Ejemplo: tareas

Un agente en la carpeta de un proyecto toma una tarea, anota el avance y la termina. Cada bloque
es el objeto `params` de una llamada `tools/call`.

```json
{"name": "list_tasks", "arguments": {"status": "todo"}}
```

```json
{"name": "claim_task", "arguments": {"id": "t-7k2m9q"}}
```

```json
{"name": "comment_task", "arguments": {"id": "t-7k2m9q", "text": "Esquema listo; falta el endpoint."}}
```

```json
{"name": "finish_task", "arguments": {"id": "t-7k2m9q", "summary": "Endpoint de login con pruebas."}}
```

La tarea queda en `review`. El usuario la revisa y la pasa a `done`.

## Ejemplo: pizarra

Un agente crea un diagrama y después agrega un paso conectado a una figura existente.

```json
{"name": "create_canvas", "arguments": {
  "name": "Flujo de pedidos",
  "direction": "right",
  "nodes": [
    {"key": "pedido", "label": "Pedido recibido"},
    {"key": "pago", "label": "¿Pago confirmado?", "shape": "diamond"}
  ],
  "edges": [{"from": "pedido", "to": "pago"}]
}}
```

La respuesta incluye `ids`, con el id de cada figura. Por ejemplo, `{"pago": "<id>"}`.

```json
{"name": "add_to_canvas", "arguments": {
  "canvas": "Flujo de pedidos",
  "nodes": [{"key": "envio", "label": "Enviar pedido"}],
  "edges": [{"from": "<id de pago>", "to": "envio", "label": "sí"}]
}}
```

Lo que había en la pizarra no cambia. Las figuras nuevas se colocan en un espacio libre.

//! Tool definitions and dispatch.

use serde_json::{json, Value};

use crate::session::Session;
use crate::{canvases, journal, notes, plans, tasks};

pub fn call(session: &mut Session, name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "list_tasks" => tasks::list(session, args),
        "get_task" => tasks::get(session, args),
        "create_tasks" => tasks::create(session, args),
        "claim_task" => tasks::claim(session, args),
        "release_task" => tasks::release(session, args),
        "update_task" => tasks::update(session, args),
        "finish_task" => tasks::finish(session, args),
        "comment_task" => tasks::comment(session, args),
        "attach_to_task" => tasks::attach(session, args),
        "search_notes" => notes::search(session, args),
        "read_note" => notes::read(session, args),
        "save_plan" => plans::save(session, args),
        "list_canvases" => canvases::list(session, args),
        "read_canvas" => canvases::read(session, args),
        "create_canvas" => canvases::create(session, args),
        "add_to_canvas" => canvases::add(session, args),
        "log_day" => journal::log(session, args),
        "read_days" => journal::read(session, args),
        _ => Err(format!("No existe la herramienta «{name}».")),
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}

pub fn definitions() -> Vec<Value> {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let list = |d: &str| json!({ "type": "array", "items": { "type": "string" }, "maxItems": 50, "description": d });
    let number = |d: &str| json!({ "type": "integer", "minimum": 0, "description": d });
    let project = text("Nombre o id (p-…) del proyecto, o «personal». Sin él: el de esta carpeta.");
    let id = text("Id de la tarea (t-…).");
    let priority =
        json!({ "type": ["string", "null"], "enum": ["urgent", "high", "medium", "low", null] });
    let new_task = json!({
        "type": "object",
        "properties": {
            "title": text("Título corto (máx. 200)."),
            "body": text("Descripción y subtareas `- [ ]` en Markdown."),
            "status": text("Columna; por defecto todo."),
            "priority": priority,
            "due": text("AAAA-MM-DD."),
            "tags": list("Etiquetas."),
            "plan": text("[[Nombre del plan]]."),
            "blocked_by": list("Ids o títulos de tareas de este lote o de la misma carpeta."),
            "links": list("[[Nombre]] o URI quetzal://, selachi://, dronte://, https://."),
        },
        "required": ["title"],
        "additionalProperties": false,
    });
    let canvas = text("Nombre de la pizarra, como lo da list_canvases.");
    let direction = json!({ "type": "string", "enum": ["down", "right", "up", "left"],
        "description": "Hacia dónde fluye el diagrama; por defecto down." });
    let node = json!({
        "type": "object",
        "properties": {
            "key": text("Nombre corto para usarlo en edges (máx. 64)."),
            "label": text("Texto de la figura (máx. 300)."),
            "shape": { "type": "string", "enum": ["rectangle", "ellipse", "diamond"] },
            "link": text("[[Nombre]] o URI quetzal://, selachi://, dronte://, https://."),
        },
        "required": ["key", "label"],
        "additionalProperties": false,
    });
    let edge = json!({
        "type": "object",
        "properties": {
            "from": text("key de un nodo de esta llamada o id de una figura de read_canvas."),
            "to": text("Igual que from."),
            "label": text("Texto de la flecha (máx. 100)."),
        },
        "required": ["from", "to"],
        "additionalProperties": false,
    });
    let nodes = json!({ "type": "array", "items": node, "maxItems": 200 });
    let edges = json!({ "type": "array", "items": edge, "maxItems": 200 });
    vec![
        tool(
            "list_tasks",
            "Lista tareas. Sin project: las del proyecto de esta carpeta.",
            json!({
                "project": text("Proyecto, «personal» o «all»."),
                "status": text("todo, in-progress, review, done u otra columna."),
                "plan": text("Nombre del plan."),
                "agent": text("Nombre de agente, o «me»."),
                "offset": number("Desde qué resultado."),
                "limit": number("Máximo 50."),
            }),
            &[],
        ),
        tool(
            "get_task",
            "Una tarea con descripción, bitácora y qué la vincula.",
            json!({ "id": id, "project": project }),
            &["id"],
        ),
        tool(
            "create_tasks",
            "Crea de 1 a 50 tareas de una vez, con dependencias entre ellas.",
            json!({
                "project": project,
                "tasks": { "type": "array", "items": new_task, "minItems": 1, "maxItems": 50 },
            }),
            &["tasks"],
        ),
        tool(
            "claim_task",
            "Toma una tarea antes de trabajar en ella (pasa a en curso).",
            json!({ "id": id, "project": project }),
            &["id"],
        ),
        tool(
            "release_task",
            "Suelta una tarea que tomaste y no vas a terminar.",
            json!({ "id": id, "project": project }),
            &["id"],
        ),
        tool(
            "update_task",
            "Cambia estado, prioridad, fecha, etiquetas, plan o dependencias. null borra.",
            json!({
                "id": id,
                "project": project,
                "status": text("Columna. «done» requiere al usuario si el tablero pide revisión."),
                "priority": priority,
                "due": { "type": ["string", "null"], "description": "AAAA-MM-DD." },
                "tags": list("Sustituye las etiquetas."),
                "plan": { "type": ["string", "null"] },
                "blocked_by": list("Sustituye las dependencias."),
            }),
            &["id"],
        ),
        tool(
            "finish_task",
            "Termina una tarea con un resumen; el tablero decide si va a revisión o a hecha.",
            json!({ "id": id, "project": project, "summary": text("Qué se hizo.") }),
            &["id", "summary"],
        ),
        tool(
            "comment_task",
            "Añade una línea a la bitácora de la tarea.",
            json!({ "id": id, "project": project, "text": text("Comentario.") }),
            &["id", "text"],
        ),
        tool(
            "attach_to_task",
            "Vincula algo (link) o copia un archivo del proyecto o la bóveda (file, máx. 10 MB).",
            json!({
                "id": id,
                "project": project,
                "link": text("[[Nombre]] o URI."),
                "file": text("Ruta del archivo, relativa a la carpeta actual o absoluta."),
            }),
            &["id"],
        ),
        tool(
            "search_notes",
            "Busca en notas, planes, tareas y documentación de proyectos.",
            json!({
                "query": text("Texto; vacío lista todo."),
                "project": text("Proyecto, «personal» o «all» (por defecto)."),
                "kind": text("note, task, board, plan, document, memory, table, query o chat."),
                "offset": number("Desde qué resultado."),
                "limit": number("Máximo 50; por defecto 20."),
            }),
            &[],
        ),
        tool(
            "read_note",
            "Lee una nota, plan o documento (hasta 256 KB por llamada).",
            json!({
                "note": text("Id de search_notes, [[Nombre]] o URI quetzal://."),
                "offset": number("next_offset de la lectura anterior."),
            }),
            &["note"],
        ),
        tool(
            "save_plan",
            "Crea un plan (title y body) o actualiza uno (note). Queda en draft o review; solo el usuario lo aprueba.",
            json!({
                "project": project,
                "note": text("Plan a actualizar."),
                "title": text("Título de un plan nuevo."),
                "body": text("Markdown del plan."),
                "status": { "type": "string", "enum": ["draft", "review"] },
            }),
            &[],
        ),
        tool(
            "list_canvases",
            "Lista las pizarras (.excalidraw). Sin project: las del proyecto de esta carpeta.",
            json!({
                "project": text("Proyecto, «personal» o «all»."),
                "offset": number("Desde qué resultado."),
                "limit": number("Máximo 50."),
            }),
            &[],
        ),
        tool(
            "read_canvas",
            "Lee una pizarra como texto: figuras con su id, conexiones, textos y vínculos.",
            json!({ "canvas": canvas, "project": project }),
            &["canvas"],
        ),
        tool(
            "create_canvas",
            "Crea una pizarra con un diagrama; las posiciones las calcula Quetzal. Máximo 200 elementos entre nodes y edges.",
            json!({
                "name": text("Nombre nuevo, opcionalmente «carpeta/Nombre»."),
                "project": project,
                "nodes": nodes,
                "edges": edges,
                "direction": direction,
            }),
            &["name", "nodes"],
        ),
        tool(
            "add_to_canvas",
            "Agrega figuras y conexiones en un espacio libre, también hacia figuras que ya están. No cambia ni borra nada. Máximo 200 elementos.",
            json!({
                "canvas": canvas,
                "project": project,
                "nodes": nodes,
                "edges": edges,
                "direction": direction,
            }),
            &["canvas"],
        ),
        tool(
            "log_day",
            "Anota en el diario de hoy algo que una persona querría leer en las notas de una versión. Solo agrega.",
            json!({
                "kind": { "type": "string", "enum": ["agregado", "cambiado", "corregido", "quitado", "interno"],
                    "description": "interno no sale en los resúmenes de versión." },
                "text": text("Una línea, máximo 500 caracteres."),
                "project": project,
                "task": text("Id (t-…) de una tarea de ese proyecto; queda vinculada."),
            }),
            &["kind", "text"],
        ),
        tool(
            "read_days",
            "Lo anotado por agentes y las tareas terminadas de un periodo (máximo 92 días). No incluye el diario del usuario.",
            json!({
                "from": text("AAAA-MM-DD."),
                "to": text("AAAA-MM-DD, incluido."),
                "project": text("Proyecto, «personal» o «all». Sin él: el de esta carpeta, o todos."),
                "offset": number("Desde qué resultado."),
                "limit": number("Máximo 50."),
            }),
            &["from", "to"],
        ),
    ]
}

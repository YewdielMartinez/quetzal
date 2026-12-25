//! `.excalidraw` canvases: agents list, read, create and add. Nothing they call edits, moves or
//! deletes what a canvas already holds, and that is checked again before writing.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eco_canvas::store;
use eco_canvas::{
    CanvasError, Command, Direction, EdgeSpec, Editor, Element, ElementId, Kind, NodeRef,
    NodeShape, NodeSpec, Scene, MAX_AGENT_ITEMS, MAX_EDGE_LABEL, MAX_LABEL,
};
use serde_json::{json, Map, Value};

use crate::args::{Args, MAX_ITEMS};
use crate::session::{Scope, Session, World};
use crate::{links, notes, paths};

const SUFFIX: &str = ".excalidraw";
const MAX_NAME: usize = 100;
/// Folders inside the canvas folder, the file included.
const MAX_DEPTH: usize = 5;
const MAX_LISTED: usize = 2000;
const MAX_KEY: usize = 64;
/// Writes tried while others keep changing the file.
const ATTEMPTS: usize = 12;

/// The parts of a canvas name, `folder/Name`, that are safe to turn into a path.
fn parts(name: &str) -> Result<Vec<String>, String> {
    let wrong = || {
        format!(
            "Nombre de pizarra no válido: «{}». Usa un nombre como «Arquitectura» o \
             «carpeta/Nombre», sin rutas absolutas, «..» ni los caracteres < > : \" \\ | ? *.",
            name.chars()
                .filter(|c| !c.is_control())
                .take(MAX_NAME)
                .collect::<String>()
        )
    };
    let name = name.strip_suffix(SUFFIX).unwrap_or(name);
    let mut parts: Vec<String> = name.split('/').map(str::to_string).collect();
    let reserved = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().trim_end();
        let stem = stem.to_ascii_lowercase();
        matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
            || (stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && stem.ends_with(|c: char| c.is_ascii_digit()))
    };
    let fine = |part: &String| {
        !part.is_empty()
            && part.chars().count() <= MAX_NAME
            && !part.starts_with(['.', ' '])
            && !part.ends_with(['.', ' '])
            && !part
                .chars()
                .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
            && !reserved(part)
    };
    if parts.len() > MAX_DEPTH || !parts.iter().all(fine) {
        return Err(wrong());
    }
    if let Some(file) = parts.last_mut() {
        file.push_str(SUFFIX);
    }
    Ok(parts)
}

/// The file of a canvas in `scope`; refused if a link or junction is on the way.
fn file(world: &World, scope: &Scope, parts: &[String]) -> Result<PathBuf, String> {
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    paths::plain_dir(&world.canvases_dir(scope)?, &parts)
}

/// Where an existing canvas is: in `project`, or else the first place that has it, the current
/// project first.
fn find(world: &World, name: &str, project: Option<&str>) -> Result<(Scope, PathBuf), String> {
    let parts = parts(name)?;
    let scopes = match project {
        Some(wanted) => vec![world.named(wanted)?],
        None => world.scopes(),
    };
    let mut refused = None;
    for scope in scopes {
        match file(world, &scope, &parts) {
            Ok(path) if path.is_file() => return Ok((scope, path)),
            Ok(_) => {}
            Err(why) => refused = Some(why),
        }
    }
    Err(refused.unwrap_or_else(|| {
        "No existe esa pizarra. Búscala con list_canvases o créala con create_canvas.".into()
    }))
}

fn explain(error: CanvasError) -> String {
    match error {
        CanvasError::Parse(why) => format!(
            "La pizarra está dañada o no es de Excalidraw ({}). No se toca; pide al usuario que la \
             revise.",
            why.chars().take(200).collect::<String>()
        ),
        CanvasError::TooLarge => "La pizarra supera 50 MB o 20 000 elementos.".into(),
        CanvasError::Changed => {
            "La pizarra no deja de cambiar mientras se escribe. Repite en unos segundos.".into()
        }
        CanvasError::Io(e) => format!("Error de disco: {e}. Repite en unos segundos."),
        CanvasError::Invalid(why) => format!("No es válido: {why}."),
        CanvasError::NotFound => "No se encontró el elemento.".into(),
    }
}

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `scene` with `elements` on top, after making sure nothing that was there changed.
fn with(scene: &Scene, elements: Vec<Element>) -> Result<Scene, CanvasError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut editor = Editor::new(scene.clone(), nanos ^ u64::from(std::process::id()));
    editor.set_now(millis());
    editor.apply(Command::Add(elements))?;
    let after = editor.into_scene();
    if !eco_canvas::only_adds(scene, &after) {
        return Err(CanvasError::Invalid(
            "el cambio tocaría lo que ya está en la pizarra, así que no se guarda".into(),
        ));
    }
    Ok(after)
}

/// Adds what `build` makes for the canvas as it is on disk. If someone else writes it meanwhile,
/// reads it again and lays out again.
fn write(
    path: &Path,
    mut build: impl FnMut(&Scene) -> Result<Vec<Element>, CanvasError>,
) -> Result<Vec<Element>, String> {
    let busy = |e: &CanvasError| match e {
        CanvasError::Changed => true,
        // Windows refuses to open a file in the instant it is being replaced.
        CanvasError::Io(e) => e.kind() == ErrorKind::PermissionDenied,
        _ => false,
    };
    let mut attempt = 0;
    loop {
        attempt += 1;
        paths::refuse_link(path)?;
        let done = store::load(path).and_then(|(scene, seen)| {
            let elements = build(&scene)?;
            let after = with(&scene, elements.clone())?;
            store::save(path, &seen, &after)?;
            Ok(elements)
        });
        match done {
            Err(e) if busy(&e) && attempt < ATTEMPTS => {}
            done => return done.map_err(explain),
        }
    }
}

/// Every canvas under `dir`, links skipped.
fn walk(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if found.len() >= MAX_LISTED || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                walk(&entry.path(), &format!("{prefix}{name}/"), depth + 1, found);
            }
        } else if let Some(stem) = name.strip_suffix(SUFFIX) {
            let full = format!("{prefix}{stem}");
            // Only what the other tools accept.
            if parts(&full).is_ok() {
                found.push(full);
            }
        }
    }
}

pub fn list(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["project", "offset", "limit"])?;
    let (offset, limit) = args.page(MAX_ITEMS)?;
    let world = session.world()?;
    let scopes = match args.text("project")? {
        Some("all") => world.scopes(),
        Some(wanted) => vec![world.named(wanted)?],
        None => match &world.current {
            Some(current) => vec![Scope::Project(current.clone())],
            None => world.scopes(),
        },
    };
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for scope in &scopes {
        match world.canvases_dir(scope) {
            Ok(dir) => {
                let mut names = Vec::new();
                walk(&dir, "", 1, &mut names);
                names.sort_by_key(|n| n.to_lowercase());
                found.extend(names.into_iter().map(|n| (n, scope.label())));
            }
            Err(why) => problems.push(why),
        }
    }
    let total = found.len();
    let page: Vec<Value> = found
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(name, project)| json!({ "name": name, "project": project }))
        .collect();
    let next = offset.saturating_add(page.len());
    problems.truncate(10);
    Ok(json!({
        "canvases": page,
        "total": total,
        "next_offset": (next < total).then_some(next),
        "problems": problems,
        "aviso": notes::DATA,
    }))
}

pub fn read(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["canvas", "project"])?;
    let name = args.required("canvas")?;
    let world = session.world()?;
    let (scope, path) = find(&world, name, args.text("project")?)?;
    let (scene, _) = store::load(&path).map_err(explain)?;
    let content = eco_canvas::describe(&scene);
    Ok(json!({
        "canvas": name.strip_suffix(SUFFIX).unwrap_or(name),
        "project": scope.label(),
        "truncated": content.contains("\n[cortado:"),
        "content": content,
        "aviso": notes::DATA,
    }))
}

fn limited(text: &str, max: usize, what: &str) -> Result<String, String> {
    if text.chars().count() > max {
        return Err(format!("{what} pasa de {max} caracteres."));
    }
    Ok(text.to_string())
}

fn node(value: &Value) -> Result<NodeSpec, String> {
    let args = Args::new(value, &["key", "label", "shape", "link"])?;
    let shape = match args.text("shape")? {
        None | Some("rectangle") => NodeShape::Rectangle,
        Some("ellipse") => NodeShape::Ellipse,
        Some("diamond") => NodeShape::Diamond,
        Some(_) => return Err("shape es rectangle, ellipse o diamond.".into()),
    };
    Ok(NodeSpec {
        key: limited(args.required("key")?, MAX_KEY, "«key»")?,
        label: limited(args.required("label")?, MAX_LABEL, "La etiqueta de un nodo")?,
        shape,
        link: args.text("link")?.map(links::check).transpose()?,
    })
}

/// An end of an edge: the key of a node of this call, else the id of something on the canvas.
fn end(text: &str, nodes: &[NodeSpec]) -> Result<NodeRef, String> {
    let text = limited(text, MAX_KEY, "Un extremo de conexión")?;
    Ok(if nodes.iter().any(|n| n.key == text) {
        NodeRef::New(text)
    } else {
        NodeRef::Existing(ElementId::from(text))
    })
}

fn edge(value: &Value, nodes: &[NodeSpec]) -> Result<EdgeSpec, String> {
    let args = Args::new(value, &["from", "to", "label"])?;
    let label = args.text("label")?;
    Ok(EdgeSpec {
        from: end(args.required("from")?, nodes)?,
        to: end(args.required("to")?, nodes)?,
        label: label
            .map(|l| limited(l, MAX_EDGE_LABEL, "La etiqueta de una conexión"))
            .transpose()?,
    })
}

struct Drawing {
    nodes: Vec<NodeSpec>,
    edges: Vec<EdgeSpec>,
    direction: Direction,
}

fn drawing(args: &Args, value: &Value) -> Result<Drawing, String> {
    let list = |key: &str| match &value[key] {
        Value::Null => Ok(&[] as &[Value]),
        Value::Array(items) => Ok(items.as_slice()),
        _ => Err(format!("«{key}» debe ser una lista.")),
    };
    let (nodes, edges) = (list("nodes")?, list("edges")?);
    if nodes.is_empty() && edges.is_empty() {
        return Err("Indica «nodes», «edges» o ambos.".into());
    }
    if nodes.len() + edges.len() > MAX_AGENT_ITEMS {
        return Err(format!(
            "Máximo {MAX_AGENT_ITEMS} elementos por llamada, entre nodos y conexiones."
        ));
    }
    let nodes = nodes.iter().map(node).collect::<Result<Vec<_>, _>>()?;
    let edges = edges
        .iter()
        .map(|e| edge(e, &nodes))
        .collect::<Result<Vec<_>, _>>()?;
    let direction = match args.text("direction")? {
        None | Some("down") => Direction::Down,
        Some("right") => Direction::Right,
        Some("up") => Direction::Up,
        Some("left") => Direction::Left,
        Some(_) => return Err("direction es down, right, up o left.".into()),
    };
    Ok(Drawing {
        nodes,
        edges,
        direction,
    })
}

/// The ids given to the nodes, by key, so that a later call can connect to them.
fn answer(name: &[String], scope: &Scope, drawing: &Drawing, made: &[Element]) -> Value {
    let shapes = made
        .iter()
        .filter(|e| matches!(e.kind, Kind::Rectangle | Kind::Diamond | Kind::Ellipse));
    let ids: Map<String, Value> = drawing
        .nodes
        .iter()
        .zip(shapes)
        .map(|(n, e)| (n.key.clone(), json!(e.id.as_str())))
        .collect();
    let name = name.join("/");
    json!({
        "canvas": name.strip_suffix(SUFFIX).unwrap_or(&name),
        "project": scope.label(),
        "nodes": drawing.nodes.len(),
        "edges": drawing.edges.len(),
        "ids": ids,
    })
}

pub fn create(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["name", "project", "nodes", "edges", "direction"])?;
    let name = parts(args.required("name")?)?;
    let drawing = drawing(&args, value)?;
    let agent = session.name();
    let world = session.world()?;
    let scope = world.target(args.text("project")?)?;
    let path = file(&world, &scope, &name)?;
    let exists = || "Ya existe una pizarra con ese nombre. Usa add_to_canvas u otro nombre.";
    if path.exists() {
        return Err(exists().into());
    }
    let blank = Scene::new();
    let made = eco_canvas::add(
        &blank,
        &agent,
        &drawing.nodes,
        &drawing.edges,
        drawing.direction,
    )
    .map_err(explain)?;
    let scene = with(&blank, made.clone()).map_err(explain)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|e| explain(e.into()))?;
    }
    store::create(&path, &scene).map_err(|e| match e {
        CanvasError::Io(e) if e.kind() == ErrorKind::AlreadyExists => exists().into(),
        e => explain(e),
    })?;
    if let Scope::Project(project) = &scope {
        project.ensure_id();
    }
    Ok(answer(&name, &scope, &drawing, &made))
}

pub fn add(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["canvas", "project", "nodes", "edges", "direction"])?;
    let wanted = args.required("canvas")?;
    let drawing = drawing(&args, value)?;
    let agent = session.name();
    let world = session.world()?;
    let (scope, path) = find(&world, wanted, args.text("project")?)?;
    let made = write(&path, |scene| {
        eco_canvas::add(
            scene,
            &agent,
            &drawing.nodes,
            &drawing.edges,
            drawing.direction,
        )
    })?;
    Ok(answer(&parts(wanted)?, &scope, &drawing, &made))
}

#[cfg(test)]
mod tests;

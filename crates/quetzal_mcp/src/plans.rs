//! `save_plan`: agents write drafts; only the user approves.

use std::path::Path;

use eco_tasks::{Plan, PlanStatus, TaskError};
use serde_json::{json, Value};

use crate::args::Args;
use crate::session::{Scope, Session, World};
use crate::{notes, paths};

const MAX_BODY: usize = 256 * 1024;

fn explain(error: TaskError) -> String {
    match error {
        TaskError::ReviewRequired => {
            "Solo el usuario aprueba planes: status es draft o review.".into()
        }
        TaskError::NotFound => "Esa nota no es un plan (type: plan).".into(),
        e => crate::tasks::explain(e, ""),
    }
}

/// The id search_notes would give for the file just written.
fn note_id(world: &World, path: &Path) -> Result<Option<String>, String> {
    let wanted = paths::canonical(path);
    let index = world.index()?;
    let found = index
        .notes()
        .find(|n| n.title() == title_of(path) && paths::canonical(n.path()) == wanted);
    Ok(found.map(|n| n.id.as_str().to_string()))
}

fn title_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn answer(world: &World, plan: &Plan) -> Result<Value, String> {
    Ok(json!({ "plan": {
        "id": note_id(world, &plan.path)?,
        "title": plan.title,
        "status": plan.status,
        "path": plan.path,
    }}))
}

pub fn save(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["project", "note", "title", "body", "status"])?;
    let status = match args.text("status")? {
        None => None,
        Some("draft") => Some(PlanStatus::Draft),
        Some("review") => Some(PlanStatus::Review),
        Some(_) => return Err(explain(TaskError::ReviewRequired)),
    };
    let body = args.text("body")?;
    if body.is_some_and(|b| b.len() > MAX_BODY) {
        return Err("El plan pasa de 256 KB.".into());
    }
    let actor = session.actor();
    let world = session.world()?;
    let Some(wanted) = args.text("note")? else {
        let title = args.required("title")?;
        let body = body.ok_or("Falta «body».")?;
        let scope = world.target(args.text("project")?)?;
        let status = status.unwrap_or(PlanStatus::Draft);
        let dir = world.plans_dir(&scope)?;
        paths::refuse_link(&dir.join(eco_tasks::LOCK_FILE))?;
        let plan = Plan::create(&dir, title, body, status, &actor).map_err(explain)?;
        if let Scope::Project(project) = &scope {
            project.ensure_id();
        }
        return answer(&world, &plan);
    };
    if args.has("title") || args.has("project") {
        return Err("Con «note» solo se cambian body y status.".into());
    }
    if body.is_none() && status.is_none() {
        return Err("Indica body o status.".into());
    }
    let vault = world.index()?;
    let note = notes::resolve(&vault, wanted)?;
    if vault.is_repo_document(&note.id) {
        return Err(
            "Es un documento del repositorio y Quetzal no lo modifica. Edítalo como código o \
             guarda un plan nuevo con title."
                .into(),
        );
    }
    if vault.roots().get(note.root).is_none_or(|r| r.read_only) {
        return Err("La carpeta de ese plan es de solo lectura.".into());
    }
    let dir = note.path().parent().ok_or("Ruta no válida.")?;
    paths::refuse_link(&dir.join(eco_tasks::LOCK_FILE))?;
    let plan = Plan::update(note.path(), status, body, &actor).map_err(explain)?;
    answer(&world, &plan)
}

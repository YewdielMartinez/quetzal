//! The task tools.

use std::fs;

use eco_tasks::{
    reference_name, Actor, Date, NewTask, Priority, Task, TaskError, TaskId, TaskPatch,
};
use serde_json::{json, Value};

use crate::args::{Args, MAX_ITEMS};
use crate::session::{Scope, Session, World};
use crate::{attach, boards, clock, links, notes};

const MAX_TITLE: usize = 200;
const MAX_BODY: usize = 256 * 1024;
const MAX_LOG: usize = 100;

/// What went wrong and what to do about it.
pub fn explain(error: TaskError, id: &str) -> String {
    match error {
        TaskError::NotFound => format!("No existe la tarea {id}. Búscala con list_tasks."),
        TaskError::AlreadyClaimed { by, since } => format!(
            "La tiene {by} desde {since}. Toma otra (list_tasks) o pide al usuario que la libere en \
             Quetzal."
        ),
        TaskError::Blocked { by } => format!(
            "Bloqueada por {}. Termina antes esas tareas; si están en revisión, espera a que el \
             usuario las dé por hechas.",
            by.join(", ")
        ),
        TaskError::ReviewRequired => "Requiere la revisión del usuario: no puedes pasarla a \
             «done», ni mover una que ya está en revisión o hecha. Para entregar usa \
             finish_task; si ya la entregaste, espera a que el usuario la revise."
            .into(),
        TaskError::Cycle => "Las dependencias forman un ciclo; revisa blocked_by.".into(),
        TaskError::Changed => {
            "El archivo cambió mientras se escribía. Léelo con get_task y repite.".into()
        }
        TaskError::Invalid(why) => format!("No es válido: {why}."),
        TaskError::Io(e) => format!("Error de disco: {e}. Repite en unos segundos."),
    }
}

fn task_id(text: &str) -> Result<TaskId, String> {
    let id = text.strip_prefix("quetzal://task/").unwrap_or(text);
    TaskId::parse(id).ok_or_else(|| {
        format!("«{text}» no es un id de tarea (t- y 6 caracteres); usa list_tasks.")
    })
}

fn summary(task: &Task, scope: &Scope) -> Value {
    json!({
        "id": task.id.as_str(),
        "uri": format!("quetzal://task/{}", task.id),
        "title": task.title,
        "project": scope.label(),
        "status": task.status,
        "priority": task.priority.map(Priority::as_str),
        "due": task.due.map(|d| d.to_string()),
        "order": task.order,
        "tags": task.tags,
        "plan": task.plan,
        "blocked_by": task.blocked_by,
        "links": task.links,
        "agent": task.agent,
        "claimed": task.claimed,
        "last_log": task.log.last().map(|e| format!("{} · {} · {}", e.when, e.actor, e.text)),
    })
}

/// The task with `id`, looked for in `project` or else everywhere, the current project first.
fn find(
    session: &mut Session,
    world: &World,
    args: &Args,
) -> Result<(Scope, TaskId, Task), String> {
    let id = task_id(args.required("id")?)?;
    let scopes = match args.text("project")? {
        Some(wanted) => vec![world.named(wanted)?],
        None => world.scopes(),
    };
    let mut refused = None;
    for scope in scopes {
        let store = match session.store(&scope, world) {
            Ok(store) => store,
            Err(e) => {
                refused = Some(e);
                continue;
            }
        };
        match store.get(&id) {
            Ok(task) => return Ok((scope, id, task)),
            Err(TaskError::NotFound) => {}
            Err(e) => return Err(explain(e, id.as_str())),
        }
    }
    Err(refused.unwrap_or_else(|| explain(TaskError::NotFound, id.as_str())))
}

pub fn list(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(
        value,
        &["project", "status", "plan", "agent", "offset", "limit"],
    )?;
    let (offset, limit) = args.page(MAX_ITEMS)?;
    let world = session.world()?;
    let me = session.name();
    let scopes = match args.text("project")? {
        Some("all") => world.scopes(),
        Some(wanted) => vec![world.named(wanted)?],
        None => match &world.current {
            Some(current) => vec![Scope::Project(current.clone())],
            None => world.scopes(),
        },
    };
    let status = args.text("status")?.map(str::to_lowercase);
    let plan = args.text("plan")?.map(reference_name);
    let agent = args
        .text("agent")?
        .map(|a| if a == "me" { me.clone() } else { a.into() });
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for scope in &scopes {
        let listing = match session.store(scope, &world) {
            Ok(store) => store.list(),
            Err(why) => {
                problems.push(why);
                continue;
            }
        };
        problems.extend(
            listing
                .problems
                .iter()
                .map(|p| format!("{}: {}", p.path.display(), p.reason)),
        );
        let wanted = listing.tasks.into_iter().filter(|t| {
            status
                .as_ref()
                .is_none_or(|s| t.status.to_lowercase() == *s)
                && plan
                    .as_ref()
                    .is_none_or(|p| t.plan.as_ref().is_some_and(|o| reference_name(o) == *p))
                && agent.as_ref().is_none_or(|a| t.agent.as_ref() == Some(a))
        });
        found.extend(wanted.map(|t| (t, scope)));
    }
    let total = found.len();
    let page: Vec<Value> = found
        .iter()
        .skip(offset)
        .take(limit)
        .map(|(task, scope)| summary(task, scope))
        .collect();
    let next = offset.saturating_add(page.len());
    problems.truncate(10);
    Ok(json!({
        "you": me,
        "tasks": page,
        "total": total,
        "next_offset": (next < total).then_some(next),
        "problems": problems,
        "aviso": notes::DATA,
    }))
}

pub fn get(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project"])?;
    let world = session.world()?;
    let (scope, id, task) = find(session, &world, &args)?;
    let mut out = summary(&task, &scope);
    let mut end = task.body.len().min(MAX_BODY);
    while !task.body.is_char_boundary(end) {
        end -= 1;
    }
    out["body"] = json!(task.body[..end]);
    out["body_truncated"] = json!(end < task.body.len());
    out["log_total"] = json!(task.log.len());
    out["log"] = task
        .log
        .iter()
        .skip(task.log.len().saturating_sub(MAX_LOG))
        .map(|e| format!("{} · {} · {}", e.when, e.actor, e.text))
        .collect();
    let index = world.index()?;
    out["linked_from"] = index
        .task_by_id(&id)
        .map(|note| notes::linked_from(&index, &note.id))
        .unwrap_or_else(|| json!([]));
    Ok(json!({ "task": out, "aviso": notes::DATA }))
}

const NEW_KEYS: [&str; 9] = [
    "title",
    "body",
    "status",
    "priority",
    "due",
    "tags",
    "plan",
    "blocked_by",
    "links",
];

fn priority(text: &str) -> Result<Priority, String> {
    Priority::parse(text).ok_or_else(|| "priority es urgent, high, medium o low.".into())
}

fn date(text: &str) -> Result<Date, String> {
    Date::parse(text).ok_or_else(|| "due es una fecha AAAA-MM-DD.".into())
}

fn new_task(value: &Value) -> Result<NewTask, String> {
    let args = Args::new(value, &NEW_KEYS)?;
    let title = args.required("title")?;
    if title.chars().count() > MAX_TITLE {
        return Err(format!("El título pasa de {MAX_TITLE} caracteres."));
    }
    let body = args.text("body")?.unwrap_or_default();
    if body.len() > MAX_BODY {
        return Err("El texto de una tarea pasa de 256 KB.".into());
    }
    let links = args.list("links")?.unwrap_or_default();
    Ok(NewTask {
        title: title.into(),
        body: body.into(),
        status: args.text("status")?.map(Into::into),
        priority: args.text("priority")?.map(priority).transpose()?,
        due: args.text("due")?.map(date).transpose()?,
        tags: args.list("tags")?.unwrap_or_default(),
        plan: args.text("plan")?.map(Into::into),
        blocked_by: args.list("blocked_by")?.unwrap_or_default(),
        links: links
            .iter()
            .map(|l| links::check(l))
            .collect::<Result<_, _>>()?,
        ..NewTask::default()
    })
}

pub fn create(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["project", "tasks"])?;
    let items = value["tasks"]
        .as_array()
        .filter(|t| !t.is_empty() && t.len() <= MAX_ITEMS)
        .ok_or_else(|| format!("«tasks» es una lista de 1 a {MAX_ITEMS} tareas."))?;
    let new = items.iter().map(new_task).collect::<Result<Vec<_>, _>>()?;
    let world = session.world()?;
    let scope = world.target(args.text("project")?)?;
    let actor = session.actor();
    let made = session
        .store(&scope, &world)?
        .create(new, &actor, &clock::now())
        .map_err(|e| match e {
            TaskError::ReviewRequired => {
                "Un agente no crea tareas ya hechas: usa status «todo».".into()
            }
            e => explain(e, ""),
        })?;
    if let Scope::Project(project) = &scope {
        project.ensure_id();
    }
    let tasks: Vec<Value> = made.iter().map(|t| summary(t, &scope)).collect();
    Ok(json!({ "tasks": tasks }))
}

fn done(task: &Task, scope: &Scope) -> Value {
    json!({ "task": summary(task, scope) })
}

pub fn claim(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project"])?;
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let name = session.name();
    let task = session
        .store(&scope, &world)?
        .claim(&id, &name, &clock::now())
        .map_err(|e| explain(e, id.as_str()))?;
    Ok(done(&task, &scope))
}

pub fn release(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project"])?;
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let actor = session.actor();
    let task = session
        .store(&scope, &world)?
        .release(&id, &actor, &clock::now())
        .map_err(|e| explain(e, id.as_str()))?;
    Ok(done(&task, &scope))
}

const CHANGES: [&str; 6] = ["status", "priority", "due", "tags", "plan", "blocked_by"];

pub fn update(session: &mut Session, value: &Value) -> Result<Value, String> {
    let mut allowed = vec!["id", "project"];
    allowed.extend(CHANGES);
    let args = Args::new(value, &allowed)?;
    if !CHANGES.iter().any(|k| args.has(k)) {
        return Err(format!("Indica qué cambiar: {}.", CHANGES.join(", ")));
    }
    let patch = TaskPatch {
        status: args.text("status")?.map(Into::into),
        priority: match args.has("priority") {
            true => Some(args.text("priority")?.map(priority).transpose()?),
            false => None,
        },
        due: match args.has("due") {
            true => Some(args.text("due")?.map(date).transpose()?),
            false => None,
        },
        tags: args.list("tags")?,
        plan: match args.has("plan") {
            true => Some(args.text("plan")?.map(Into::into)),
            false => None,
        },
        blocked_by: args.list("blocked_by")?,
        ..TaskPatch::default()
    };
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let board = boards::strictest(&world, &scope)?;
    let actor = session.actor();
    let task = session
        .store(&scope, &world)?
        .update(&id, patch, &actor, &board, &clock::now())
        .map_err(|e| explain(e, id.as_str()))?;
    Ok(done(&task, &scope))
}

pub fn finish(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project", "summary"])?;
    let text = args.required("summary")?;
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let board = boards::strictest(&world, &scope)?;
    let actor = session.actor();
    let task = session
        .store(&scope, &world)?
        .finish(&id, text, &actor, &board, &clock::now())
        .map_err(|e| explain(e, id.as_str()))?;
    Ok(done(&task, &scope))
}

pub fn comment(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project", "text"])?;
    let text = args.required("text")?;
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let actor = session.actor();
    let task = session
        .store(&scope, &world)?
        .comment(&id, text, &actor, &clock::now())
        .map_err(|e| explain(e, id.as_str()))?;
    Ok(done(&task, &scope))
}

pub fn attach(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["id", "project", "link", "file"])?;
    let (link, file) = (args.text("link")?, args.text("file")?);
    if link.is_some() == file.is_some() {
        return Err("Indica «link» o «file», uno de los dos.".into());
    }
    let link = link.map(links::check).transpose()?;
    let world = session.world()?;
    let (scope, id, _) = find(session, &world, &args)?;
    let actor: Actor = session.actor();
    let (copied, link) = match (link, file) {
        (Some(link), _) => (None, link),
        (None, file) => {
            let (path, new, link) = attach::copy(&world, &scope, &id, file.unwrap_or_default())?;
            (new.then_some(path), link)
        }
    };
    let written = session
        .store(&scope, &world)?
        .attach(&id, &link, &actor, &clock::now());
    match written {
        Ok(task) => Ok(done(&task, &scope)),
        Err(e) => {
            if let Some(path) = copied {
                let _ = fs::remove_file(path);
            }
            Err(explain(e, id.as_str()))
        }
    }
}

//! The diary tools: what agents did, one line per entry, and reading it back.

use std::fs;
use std::io::ErrorKind;

use eco_journal::{local, parse_agents, Day, Kind, Line, Places, Span, LOCK_FILE};
use eco_tasks::{done_entry, TaskId};
use serde_json::{json, Value};

use crate::args::{Args, MAX_ITEMS};
use crate::session::{Scope, Session, World};
use crate::{clock, notes, paths, tasks};

const MAX_DAYS: i64 = 92;
const OFF: &str = "El usuario desactivó en Ajustes que los agentes escriban en el diario. \
No se escribió nada.";

fn places(world: &World) -> Places {
    Places {
        folder: world.config.journal_folder.clone(),
        format: world.config.daily_format.clone(),
    }
}

/// The agents' file of `day`, after checking no link leads somewhere else.
fn agents_file(world: &World, places: &Places, day: Day) -> Result<std::path::PathBuf, String> {
    let rel = places.agents(day);
    let mut parts: Vec<&str> = rel.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    if parts.contains(&"..") {
        return Err("La carpeta del diario no está dentro de la bóveda.".into());
    }
    let dir = paths::plain_dir(&world.config.vault, &parts)?;
    let file = dir.join(name);
    paths::refuse_link(&file)?;
    paths::refuse_link(&dir.join(LOCK_FILE))?;
    Ok(file)
}

pub fn log(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["kind", "text", "project", "task"])?;
    let kind = Kind::parse(args.required("kind")?)
        .ok_or_else(|| format!("kind es {}.", Kind::ALL.map(Kind::word).join(", ")))?;
    let text = args.required("text")?;
    let world = session.world()?;
    if !world.config.journal_agents {
        return Err(OFF.into());
    }
    let scope = world.target(args.text("project")?)?;
    let link = match args.text("task")? {
        Some(id) => {
            let id = id.strip_prefix("quetzal://task/").unwrap_or(id);
            let parsed = TaskId::parse(id).ok_or_else(|| {
                format!("«{id}» no es un id de tarea (t- y 6 caracteres); usa list_tasks.")
            })?;
            let task = session
                .store(&scope, &world)?
                .get(&parsed)
                .map_err(|e| tasks::explain(e, id))?;
            // A name that cannot go inside `[[…]]` is left out rather than altered.
            let name = task.title;
            (!name.contains("[[") && !name.contains("]]")).then_some(name)
        }
        None => None,
    };
    let (day, time) = local(&clock::now()).ok_or("No se pudo saber la fecha de hoy.")?;
    let line = Line {
        time,
        agent: session.name(),
        kind,
        text: text.into(),
        link,
    };
    let places = places(&world);
    agents_file(&world, &places, day)?;
    eco_journal::log(&world.config.vault, &places, day, scope.label(), &line)
        .map_err(|e| format!("No se pudo anotar: {e}."))?;
    Ok(json!({
        "day": day.iso(),
        "time": line.time,
        "project": scope.label(),
        "agent": line.agent,
        "kind": kind.word(),
    }))
}

fn day(args: &Args, key: &str) -> Result<Day, String> {
    Day::parse_iso(args.required(key)?).ok_or_else(|| format!("«{key}» es una fecha AAAA-MM-DD."))
}

/// `(day, time, entry)`, the first two to order by.
type Entry = (Day, String, Value);

pub fn read(session: &mut Session, value: &Value) -> Result<Value, String> {
    let args = Args::new(value, &["from", "to", "project", "offset", "limit"])?;
    let (from, to) = (day(&args, "from")?, day(&args, "to")?);
    if to < from {
        return Err("«from» no puede ir después de «to».".into());
    }
    if to.since(from) >= MAX_DAYS {
        return Err(format!("El periodo pasa de {MAX_DAYS} días; pide menos."));
    }
    let (offset, limit) = args.page(MAX_ITEMS)?;
    let world = session.world()?;
    // `None` is every project.
    let only = match args.text("project")? {
        Some("all") => None,
        Some(wanted) => Some(world.named(wanted)?),
        None => world.current.clone().map(Scope::Project),
    };
    let places = places(&world);
    let mut found: Vec<Entry> = Vec::new();
    let mut problems = Vec::new();

    let mut at = from;
    while at <= to {
        let path = agents_file(&world, &places, at)?;
        match fs::read_to_string(&path) {
            Ok(text) => {
                for section in parse_agents(&text) {
                    let wanted = only.as_ref().is_none_or(|scope| {
                        scope.label().to_lowercase() == section.project.to_lowercase()
                    });
                    if !wanted {
                        continue;
                    }
                    for line in section.lines {
                        let entry = json!({
                            "type": "line",
                            "day": at.iso(),
                            "time": line.time,
                            "project": section.project,
                            "agent": line.agent,
                            "kind": line.kind.word(),
                            "text": line.text,
                            "link": line.link,
                        });
                        found.push((at, line.time, entry));
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => problems.push(format!("{}: {e}", path.display())),
        }
        if at == at.next() {
            break;
        }
        at = at.next();
    }

    let span = Span::over(from, to);
    let scopes = only.map_or_else(|| world.scopes(), |scope| vec![scope]);
    for scope in &scopes {
        let listing = match session.store(scope, &world) {
            Ok(store) => store.list(),
            Err(why) => {
                problems.push(why);
                continue;
            }
        };
        for task in &listing.tasks {
            let done = done_entry(task).filter(|e| span.has_stamp(&e.when));
            let Some((day, time)) = done.and_then(|e| local(&e.when)) else {
                continue;
            };
            let entry = json!({
                "type": "finished",
                "day": day.iso(),
                "time": time,
                "project": scope.label(),
                "id": task.id.as_str(),
                "title": task.title,
            });
            found.push((day, time, entry));
        }
    }

    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let total = found.len();
    let page: Vec<Value> = found
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|(.., entry)| entry)
        .collect();
    let next = offset.saturating_add(page.len());
    problems.truncate(10);
    Ok(json!({
        "entries": page,
        "total": total,
        "next_offset": (next < total).then_some(next),
        "problems": problems,
        "aviso": notes::DATA,
    }))
}

#[cfg(test)]
mod tests;

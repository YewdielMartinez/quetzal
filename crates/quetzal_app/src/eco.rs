//! Quetzal's end of the ecosystem link (`eco_link`): the server of this instance, what an
//! incoming request asks for, where a received note goes and which note a link names. No UI; the
//! window's side is `app/eco.rs`.
//!
//! No idle cost: the server is a thread blocked on the pipe and its requests reach the UI through
//! a channel awaited by a task.
//!
//! Requests are untrusted (any process of the user, any web page through `quetzal://`): they can
//! only open a note, open the search or add a new note inside the mounted folders.

use std::cmp::Reverse;
use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};
use std::path::Path;
use std::time::Duration;

use eco_link::{
    request_channel, App, Incoming, LinkClient, LinkError, LinkServer, LinkUri, Request,
    ServerConfig, DEFAULT_TIMEOUT,
};
use quetzal_vault::{
    NoteId, NoteRecord, ProjectLookup, ProjectRef, Root, RootKind, Vault, VaultError,
};

use crate::settings::same_folder;

/// How long a request waits for the UI. Below the client's [`DEFAULT_TIMEOUT`].
const REPLY_TIMEOUT: Duration = Duration::from_secs(4);
/// What a second launch without a link sends: raise the running window.
pub const FOCUS_TARGET: &str = "quetzal://focus";
const MAX_STEM_CHARS: usize = 100;

/// Pipe of `app`. A separate data directory (tests, demos) gets its own names and never reaches
/// the user's real apps.
pub fn pipe_name(app: App, data_dir: Option<&Path>) -> String {
    let Some(dir) = data_dir else {
        return app.pipe_name();
    };
    let mut hasher = DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut hasher);
    format!("{}-{:016x}", app.pipe_name(), hasher.finish())
}

pub struct Listening {
    pub server: LinkServer,
    pub requests: async_channel::Receiver<Incoming>,
}

pub enum Startup {
    /// This process goes on; without a listener when the pipe could not be taken.
    Continue(Option<Listening>),
    /// Another instance has the pipe and took the link: exit.
    HandedOver,
}

/// Listens on `pipe`, or hands `uri` to the instance that already does.
pub fn start(pipe: &str, uri: Option<&str>) -> Startup {
    let (handler, requests) = request_channel(REPLY_TIMEOUT);
    let mut config = ServerConfig::new(App::Quetzal);
    config.pipe_name = pipe.to_string();
    config.version = env!("CARGO_PKG_VERSION").to_string();
    match LinkServer::spawn_with(config, handler) {
        Ok(server) => Startup::Continue(Some(Listening { server, requests })),
        Err(LinkError::AlreadyRunning) => {
            // An owner that does not answer is hung or closing: start anyway.
            if forward(pipe, uri.unwrap_or(FOCUS_TARGET)) {
                Startup::HandedOver
            } else {
                Startup::Continue(None)
            }
        }
        Err(e) => {
            eprintln!("quetzal: no se pudo abrir la conexión local: {e}");
            Startup::Continue(None)
        }
    }
}

/// Sends `Open` to the instance on `pipe`. `false` when nobody answered.
fn forward(pipe: &str, uri: &str) -> bool {
    let request = Request::Open {
        target: uri.to_string(),
    };
    // The first instance may still be creating its pipe: retry for ~2 s.
    for _ in 0..20 {
        match LinkClient::send_to(pipe, &request, DEFAULT_TIMEOUT) {
            Ok(_) => return true,
            Err(LinkError::NotRunning) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                eprintln!("quetzal: no se pudo entregar el enlace: {e}");
                return false;
            }
        }
    }
    false
}

/// A note another app asks to keep.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Draft {
    pub project: Option<String>,
    pub title: String,
    pub body: String,
    pub front_matter: BTreeMap<String, String>,
    /// Set for a task (`CreateTask`); it waits in the same queue as a note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<TaskExtra>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TaskExtra {
    pub links: Vec<String>,
    pub priority: Option<String>,
}

pub fn answer(responder: Option<eco_link::Responder>, reply: eco_link::Reply) {
    if let Some(responder) = responder {
        responder.reply(reply);
    }
}

/// The mounted project a task asked for, by id or folder; `None` for the personal vault.
pub fn resolve_project(vault: &Vault, project: Option<&str>) -> Result<Option<ProjectRef>, String> {
    let Some(wanted) = project.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if wanted.starts_with("p-") {
        let index = vault.project_index();
        let found = vault.mounted_projects().into_iter().find_map(|p| {
            let file = eco_project::read(&p.path).ok().flatten()?;
            (file.id.as_str() == wanted).then(|| index.lookup(&file.id))
        });
        return match found {
            Some(ProjectLookup::Found(project)) => Ok(Some(project)),
            Some(ProjectLookup::Conflict(_)) => Err(format!("Hay dos carpetas con el id {wanted}")),
            _ => Err(format!("No hay un proyecto montado con el id {wanted}")),
        };
    }
    vault
        .mounted_projects()
        .into_iter()
        .find(|p| same_folder(&p.path, Path::new(wanted)))
        .map(Some)
        .ok_or_else(|| "Esa carpeta no es un proyecto montado en Quetzal".to_string())
}

/// What a request or a `quetzal://` argument asks the window to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Focus,
    /// `project` settles which note a shared file name means.
    OpenNote {
        path: String,
        project: Option<String>,
    },
    Search(String),
    Save(Draft),
    /// By id (`t-…`).
    OpenTask(String),
    /// A whiteboard, by path inside a mounted folder.
    OpenCanvas {
        path: String,
        project: Option<String>,
    },
    /// A board file, by path inside a mounted folder.
    OpenBoard {
        path: String,
        project: Option<String>,
    },
}

pub fn action_of_uri(uri: &str) -> Result<Action, String> {
    if uri.trim_end_matches('/').eq_ignore_ascii_case(FOCUS_TARGET) {
        return Ok(Action::Focus);
    }
    // `quetzal://note/<path>?project=<name>` is Quetzal's own addition: a `?` of the path itself
    // travels as `%3F`.
    if let Some((base, params)) = uri.split_once('?') {
        match base.parse() {
            Ok(LinkUri::QuetzalNote { path }) => {
                let project = project_param(params);
                return Ok(Action::OpenNote { path, project });
            }
            Ok(LinkUri::QuetzalBoard { path }) => {
                let project = project_param(params);
                return Ok(Action::OpenBoard { path, project });
            }
            Ok(LinkUri::QuetzalCanvas { path }) => {
                let project = project_param(params);
                return Ok(Action::OpenCanvas { path, project });
            }
            _ => {}
        }
    }
    match uri.parse::<LinkUri>() {
        Ok(LinkUri::QuetzalNote { path }) => Ok(Action::OpenNote {
            path,
            project: None,
        }),
        Ok(LinkUri::QuetzalSearch { query }) => Ok(Action::Search(query)),
        Ok(LinkUri::QuetzalTask { id }) => Ok(Action::OpenTask(id)),
        Ok(LinkUri::QuetzalBoard { path }) => Ok(Action::OpenBoard {
            path,
            project: None,
        }),
        Ok(LinkUri::QuetzalCanvas { path }) => Ok(Action::OpenCanvas {
            path,
            project: None,
        }),
        Ok(_) => Err("El enlace no es de Quetzal".into()),
        Err(e) => Err(format!("Enlace no válido: {e}")),
    }
}

fn project_param(params: &str) -> Option<String> {
    let value = params
        .trim_end_matches('/')
        .split('&')
        .find_map(|p| p.strip_prefix("project="))?;
    // Decoded by the same rules as the search of a link.
    match format!("quetzal://search?q={value}").parse() {
        Ok(LinkUri::QuetzalSearch { query }) => Some(query).filter(|q| !q.trim().is_empty()),
        _ => None,
    }
}

/// `Ping` never gets here (the server answers it).
pub fn action_of(request: Request) -> Result<Action, String> {
    match request {
        Request::Open { target } => action_of_uri(&target),
        Request::SaveNote {
            project,
            title,
            body,
            front_matter,
        } => Ok(Action::Save(Draft {
            project,
            title,
            body,
            front_matter,
            task: None,
        })),
        Request::Ping | Request::SendToComposer { .. } => {
            Err("Quetzal no admite esta petición".into())
        }
        Request::CreateTask {
            project,
            title,
            body,
            links,
            priority,
        } => Ok(Action::Save(Draft {
            project,
            title,
            body,
            front_matter: BTreeMap::new(),
            task: Some(TaskExtra { links, priority }),
        })),
        Request::StartTask { .. } => {
            Err("Esta versión de Quetzal aún no admite iniciar tareas".into())
        }
    }
}

/// A file name (without extension) for `title`.
pub fn file_stem(title: &str) -> String {
    // These would break `[[links]]` to the note.
    let plain: String = title
        .chars()
        .filter(|c| !"[]#^|".contains(*c))
        .take(MAX_STEM_CHARS)
        .collect();
    eco_notes::sanitize_name(&plain)
        // `CON.x` is as reserved as `CON`.
        .filter(|s| {
            s.split('.')
                .next()
                .and_then(eco_notes::sanitize_name)
                .is_some()
        })
        .unwrap_or_else(|| "Nota".into())
}

/// Whether `project` (a name, as Selachi and Dronte send it, or a path) is the project of `root`.
fn is_project(root: &Root, project: &str) -> bool {
    let RootKind::SelachiProject { name } = &root.kind else {
        return false;
    };
    // `<project>/.selachi/notes`.
    let dir = root.path.ancestors().nth(2);
    let same = |a: &str| a.to_lowercase() == project.to_lowercase();
    same(name)
        || dir.is_some_and(|d| {
            d.file_name().is_some_and(|n| same(&n.to_string_lossy())) || same(&d.to_string_lossy())
        })
}

/// Whether `draft` names a project whose notes are not mounted: Selachi may have added it since.
pub fn lacks_project(roots: &[Root], draft: &Draft) -> bool {
    draft
        .project
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .is_some_and(|p| !roots.iter().any(|r| !r.read_only && is_project(r, p)))
}

/// The app a received note comes from, which names its folder in the vault.
fn source_folder(front: &BTreeMap<String, String>) -> Option<&'static str> {
    let source = front.get("source").map_or("", String::as_str);
    let kind = front.get("type").map_or("", String::as_str);
    if source.starts_with("selachi:") {
        Some("Selachi")
    } else if source.starts_with("dronte:") {
        Some("Dronte")
    } else {
        match kind {
            "chat" => Some("Selachi"),
            "table" | "query" => Some("Dronte"),
            _ => None,
        }
    }
}

/// Root number and folder for a received note: the project's own notes when it is mounted, else
/// the vault, under the sender's folder or the configured one for new notes.
pub fn target_of(roots: &[Root], draft: &Draft, new_note_folder: &str) -> (usize, String) {
    let project = draft
        .project
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    // A name shared by two projects goes to the first: Selachi's pinned and recent ones.
    let found = project.and_then(|p| roots.iter().position(|r| !r.read_only && is_project(r, p)));
    match found {
        Some(root) => (root, String::new()),
        None => {
            let folder = source_folder(&draft.front_matter).unwrap_or(new_note_folder);
            (0, folder.trim_matches(['/', '\\']).to_string())
        }
    }
}

/// One line, so a value can never break out of the front matter.
fn front_value(value: &str) -> String {
    let line = value
        .split(|c: char| c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let line = line.trim();
    let quoted = line.starts_with(['"', '\'']);
    if !quoted && !line.contains('"') && (line.contains(": ") || line.contains(" #")) {
        format!("\"{line}\"")
    } else {
        line.to_string()
    }
}

fn front_fields(draft: &Draft) -> Vec<(String, String)> {
    let mut front = draft.front_matter.clone();
    if let Some(project) = draft.project.as_ref().filter(|p| !p.trim().is_empty()) {
        front
            .entry("project".into())
            .or_insert_with(|| project.clone());
    }
    let order = |key: &str| match key {
        "type" => 0,
        "source" => 1,
        "project" => 2,
        "tags" => 3,
        _ => 4,
    };
    let mut fields: Vec<(String, String)> = front
        .into_iter()
        .filter(|(k, _)| {
            !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
        .map(|(k, v)| (k, front_value(&v)))
        .collect();
    fields.sort_by_key(|(k, _)| order(k));
    fields
}

/// Writes a received note as a new file; an existing one is never replaced.
pub fn save_note(
    vault: &mut Vault,
    draft: &Draft,
    new_note_folder: &str,
) -> Result<NoteId, String> {
    let (root, folder) = target_of(vault.roots(), draft, new_note_folder);
    let stem = file_stem(&draft.title);
    let title = front_value(&draft.title);
    // The title is kept in the front matter only when the file name could not hold it.
    let title = if stem == draft.title.trim() {
        ""
    } else {
        title.as_str()
    };
    let fields = front_fields(draft);
    let fields: Vec<(&str, &str)> = fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut folder = folder.as_str();
    let mut number = 1;
    loop {
        let name = if number == 1 {
            stem.clone()
        } else {
            format!("{stem}-{number}")
        };
        let rel = if folder.is_empty() {
            format!("{name}.md")
        } else {
            format!("{folder}/{name}.md")
        };
        // Without a title of its own the file name is the title.
        let title = if title.is_empty() {
            name.as_str()
        } else {
            title
        };
        match vault.create_note(root, &rel, title, &fields, &draft.body) {
            Ok(id) => return Ok(id),
            Err(VaultError::Exists(_)) if number < 1000 => number += 1,
            // A badly written "folder for new notes" must not lose the note.
            Err(VaultError::InvalidName) if !folder.is_empty() => folder = "",
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The link to a note: what the sender gets back.
pub fn note_uri(note: &NoteRecord) -> String {
    LinkUri::QuetzalNote {
        path: note.rel_path.clone(),
    }
    .to_string()
}

/// The note `path` names: a path relative to a mounted folder, or only a file name (what Selachi
/// sends), where the notes of `project` win, then any project's. Among equals the most recently
/// changed.
pub fn find_note(vault: &Vault, path: &str, project: Option<&str>) -> Option<NoteId> {
    let wanted = path.to_lowercase();
    let bare = !wanted.contains('/');
    let matches = |rel: &str| {
        let rel = rel.to_lowercase();
        let name = if bare {
            rel.rsplit('/').next().unwrap_or(&rel)
        } else {
            &rel
        };
        name == wanted || name.strip_suffix(".md") == Some(wanted.as_str())
    };
    let rank = |note: &NoteRecord| {
        let root = vault.roots().get(note.root);
        let other = !project.is_some_and(|p| root.is_some_and(|r| is_project(r, p)));
        let kind = root.map(|r| &r.kind);
        let order = match kind {
            Some(RootKind::SelachiProject { .. }) if bare => 0,
            Some(RootKind::Vault) => 1,
            _ => 2,
        };
        // At the top of its folder before deeper down, then the newest.
        (
            other,
            order,
            note.rel_path.matches('/').count(),
            Reverse(note.mtime),
        )
    };
    vault
        .notes()
        .filter(|n| matches(&n.rel_path))
        .min_by_key(|n| rank(n))
        .map(|n| n.id.clone())
        .or_else(|| vault.resolve_link(path))
}

#[cfg(test)]
#[path = "eco_tests.rs"]
mod tests;

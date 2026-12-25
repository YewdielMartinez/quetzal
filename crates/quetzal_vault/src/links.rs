//! Typed links between notes, tasks, documents and the other apps. Targets that no longer exist
//! are kept and reported as [`LinkTarget::Missing`].

use std::collections::HashMap;
use std::path::PathBuf;

use eco_link::LinkUri;
use eco_tasks::TaskId;

use crate::board_query::CANVAS_URI;
use crate::model::{NoteId, NoteRecord, RootKind};
use crate::query::{folder_of, link_target, strip_note_ext};
use crate::scan::{key, Entry};
use crate::vault::Vault;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LinkKind {
    /// `enlaza`: in the text.
    Enlaza,
    /// `referencia`: `links`.
    Referencia,
    /// `bloquea`: an entry of `blocked-by`; the target blocks the note that lists it.
    Bloquea,
    /// `pertenece-a`: `plan`.
    PerteneceA,
}

impl LinkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enlaza => "enlaza",
            Self::Referencia => "referencia",
            Self::Bloquea => "bloquea",
            Self::PerteneceA => "pertenece-a",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    /// A note, task, board, plan or document.
    Note(NoteId),
    /// An attachment, such as a picture or a canvas.
    File(PathBuf),
    /// Something of another app, which cannot be checked from here.
    Uri(String),
    /// Nothing answers to it now.
    Missing,
}

/// A link written in (or stored for) a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    /// `[[name]]`, a bare name or a URI.
    pub text: String,
    pub target: LinkTarget,
}

/// Something that links here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Incoming {
    pub from: NoteId,
    pub kind: LinkKind,
    pub text: String,
}

/// The `links`, `blocked-by` and `plan` entries of a front matter.
pub(crate) fn typed(front: &[(String, String)]) -> Vec<(LinkKind, String)> {
    let mut out = Vec::new();
    for (key, value) in front {
        let kind = match key.to_ascii_lowercase().as_str() {
            "links" => LinkKind::Referencia,
            "blocked-by" => LinkKind::Bloquea,
            "plan" => LinkKind::PerteneceA,
            _ => continue,
        };
        out.extend(
            eco_tasks::parse_list(value)
                .into_iter()
                .filter(|item| !item.trim().is_empty())
                .map(|item| (kind, item)),
        );
    }
    out
}

/// `quetzal://…?project=<name>`, Quetzal's own addition to the shared syntax: the link without
/// it and the project it names.
fn own_project(link: &str) -> Option<(String, Option<String>)> {
    if !link.starts_with("quetzal://") || link.starts_with("quetzal://search") {
        return None;
    }
    let (base, params) = link.split_once('?')?;
    let value = params
        .trim_end_matches('/')
        .split('&')
        .find_map(|p| p.strip_prefix("project="))?;
    // Decoded by the same rules as the search of a link.
    let wanted = match format!("quetzal://search?q={value}").parse() {
        Ok(LinkUri::QuetzalSearch { query }) => Some(query),
        _ => None,
    };
    Some((base.to_string(), wanted))
}

/// What is inside `[[...]]`, or the text itself.
fn inner(text: &str) -> String {
    eco_notes::links(text)
        .into_iter()
        .next()
        .unwrap_or_else(|| text.trim().to_string())
}

impl Vault {
    /// Every link of a note as written: in the body, in its front matter and, for a repo
    /// document, the ones stored for it.
    pub(crate) fn raw_links(&self, note: &NoteRecord) -> Vec<(LinkKind, String)> {
        let body = note
            .links
            .iter()
            .map(|l| format!("[[{l}]]"))
            .chain(note.references.iter().cloned())
            .chain(note.source.iter().filter(|s| s.contains("://")).cloned());
        let mut out: Vec<(LinkKind, String)> = Vec::new();
        let stored = self.stored_links(note);
        let all = body
            .map(|text| (LinkKind::Enlaza, text))
            .chain(note.typed.iter().cloned())
            .chain(stored.into_iter().map(|t| (LinkKind::Referencia, t)));
        for link in all {
            if !out.contains(&link) {
                out.push(link);
            }
        }
        out
    }

    pub(crate) fn resolve(&self, from: &NoteRecord, kind: LinkKind, text: &str) -> LinkTarget {
        self.resolve_at(from.root, Some(from), kind, text)
    }

    /// [`Vault::resolve`] for a link written in root `root`, by a note or by a board.
    pub(crate) fn resolve_at(
        &self,
        root: usize,
        from: Option<&NoteRecord>,
        kind: LinkKind,
        text: &str,
    ) -> LinkTarget {
        let mut name = inner(text);
        let mut root = root;
        if let Some((base, wanted)) = own_project(&name) {
            root = wanted.and_then(|w| self.project_root(&w)).unwrap_or(root);
            name = base;
        }
        let note = |found: Option<&NoteRecord>| {
            found.map_or(LinkTarget::Missing, |n| LinkTarget::Note(n.id.clone()))
        };
        let board = |found: Option<&crate::BoardRecord>| {
            found.map_or(LinkTarget::Missing, |b| {
                LinkTarget::File(b.path().to_path_buf())
            })
        };
        if name.starts_with(CANVAS_URI) {
            return board(self.resolve_board(&name, Some(root)));
        }
        match name.parse::<LinkUri>() {
            Ok(LinkUri::QuetzalTask { id }) => {
                return note(TaskId::parse(&id).and_then(|id| self.task_by_id(&id)));
            }
            Ok(LinkUri::QuetzalNote { path } | LinkUri::QuetzalBoard { path }) => {
                return note(self.resolve_from_root(&path, Some(root)));
            }
            _ if name.contains("://") => return LinkTarget::Uri(name),
            _ => {}
        }
        // A blocker is what `eco_tasks` would find: a task of the same folder.
        if let Some(from) = from.filter(|f| kind == LinkKind::Bloquea && f.task.is_some()) {
            let folder = folder_of(&key(from.path())).to_string();
            let wanted = eco_tasks::reference_name(text);
            let found = self.names().siblings.get(&(folder, wanted));
            return note(found.and_then(|k| self.note_at(k)));
        }
        if let Some(found) = self.resolve_from_root(&name, Some(root)) {
            return LinkTarget::Note(found.id.clone());
        }
        if let Some(found) = TaskId::parse(&name).and_then(|id| self.task_by_id(&id)) {
            return LinkTarget::Note(found.id.clone());
        }
        if let Some(found) = self.board_by_name(&name, Some(root)) {
            return board(Some(found));
        }
        let file = name.split('#').next().unwrap_or_default().trim();
        match self
            .names()
            .files
            .get(&file.to_lowercase())
            .and_then(|k| self.files.get(k))
        {
            Some(Entry::File(file)) => LinkTarget::File(file.path.clone()),
            _ => LinkTarget::Missing,
        }
    }

    /// The notes root of the mounted project called `name`.
    fn project_root(&self, name: &str) -> Option<usize> {
        self.roots().iter().position(|r| {
            matches!(&r.kind, RootKind::SelachiProject { name: own }
                | RootKind::ProjectDocs { name: own, .. } if own.eq_ignore_ascii_case(name))
        })
    }

    /// The task notes of each plan, by where their `plan` leads. One pass over the tasks.
    pub fn plan_tasks(&self) -> HashMap<NoteId, Vec<NoteId>> {
        let mut out: HashMap<NoteId, Vec<NoteId>> = HashMap::new();
        for note in self.notes().filter(|n| n.task.is_some()) {
            // A copy kept as an attachment of a task is not a task.
            if note
                .rel_path
                .split('/')
                .any(|p| p.eq_ignore_ascii_case("adjuntos"))
            {
                continue;
            }
            let plans = note.typed.iter().filter(|l| l.0 == LinkKind::PerteneceA);
            for (kind, text) in plans {
                if let LinkTarget::Note(plan) = self.resolve(note, *kind, text) {
                    out.entry(plan).or_default().push(note.id.clone());
                }
            }
        }
        out
    }

    /// A link text that leads from `from` to `to`: the task's URI, else the shortest
    /// `[[name]]` or `[[folder/name]]` that does.
    pub fn link_text(&self, from: &NoteId, to: &NoteId) -> Option<String> {
        let source = self.get(from)?;
        let target = self.get(to)?;
        if let Some(task) = &target.task {
            return Some(format!("quetzal://task/{}", task.id));
        }
        self.link_text_in(source.root, to)
    }

    /// The `[[name]]` that leads to `to` from a note of root number `root`.
    pub fn link_text_in(&self, root: usize, to: &NoteId) -> Option<String> {
        let target = self.get(to)?;
        let bare = strip_note_ext(&target.rel_path);
        [target.stem(), bare]
            .into_iter()
            .find(|name| {
                self.resolve_from_root(name, Some(root))
                    .is_some_and(|n| &n.id == to)
            })
            .map(|name| format!("[[{name}]]"))
    }

    /// The task with this id. With a repeated id (see [`Vault::problems`]) the first one.
    pub fn task_by_id(&self, id: &TaskId) -> Option<&NoteRecord> {
        self.note_at(self.names().task_ids.get(id.as_str())?)
    }

    /// The links of a note with where each one leads.
    pub fn links_of(&self, id: &NoteId) -> Vec<Link> {
        let Some(note) = self.get(id) else {
            return Vec::new();
        };
        self.raw_links(note)
            .into_iter()
            .map(|(kind, text)| Link {
                target: self.resolve(note, kind, &text),
                kind,
                text,
            })
            .collect()
    }

    /// Everything that links to a note, task or document, whatever the kind of link.
    pub fn linked_from(&self, id: &NoteId) -> Vec<Incoming> {
        let Some(target) = self.get(id) else {
            return Vec::new();
        };
        let mut names = vec![target.stem().to_lowercase(), target.title().to_lowercase()];
        names.extend(target.task.iter().map(|t| t.id.as_str().to_string()));
        // Only links that could name it are resolved.
        names.push("quetzal://".to_string());
        let mut out = Vec::new();
        for note in self.notes().filter(|n| &n.id != id) {
            for (kind, text) in self.raw_links(note) {
                let lower = text.to_lowercase();
                if names.iter().any(|n| lower.contains(n.as_str()))
                    && matches!(self.resolve(note, kind, &text), LinkTarget::Note(to) if &to == id)
                {
                    out.push(Incoming {
                        from: note.id.clone(),
                        kind,
                        text,
                    });
                }
            }
        }
        out
    }

    /// Everything that links to a `dronte://`, `selachi://` or `quetzal://` URI as written.
    pub fn linked_from_uri(&self, uri: &str) -> Vec<Incoming> {
        let wanted = uri.trim_end_matches('/');
        let mut out = Vec::new();
        for note in self.notes() {
            for (kind, text) in self.raw_links(note) {
                if text.contains("://") && inner(&text).trim_end_matches('/') == wanted {
                    out.push(Incoming {
                        from: note.id.clone(),
                        kind,
                        text,
                    });
                }
            }
        }
        out
    }

    /// The name a link written as `text` asks for, lowercase.
    pub(crate) fn asked(text: &str) -> String {
        link_target(&inner(text)).to_lowercase()
    }
}

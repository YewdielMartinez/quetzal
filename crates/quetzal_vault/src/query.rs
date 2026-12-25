//! Read-only queries. Nothing derived is stored except the name table, so updates stay simple.

use std::collections::{BTreeMap, HashMap};

use crate::board_query::strip_board_ext;
use crate::model::{Mention, NoteId, NoteKind, NoteRecord, Root};
use crate::parse;
use crate::scan::Entry;
use crate::vault::Vault;

/// A link target without brackets, alias, heading, block or note extension.
pub(crate) fn link_target(text: &str) -> String {
    let t = text.trim();
    let t = t
        .strip_prefix("[[")
        .and_then(|t| t.strip_suffix("]]"))
        .unwrap_or(t);
    let t = t.split(['|', '#']).next().unwrap_or("").trim();
    strip_note_ext(t).replace('\\', "/")
}

pub(crate) fn strip_note_ext(t: &str) -> &str {
    match t.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("txt") => {
            stem
        }
        _ => t,
    }
}

/// What links can point at, by name.
#[derive(Debug, Default)]
pub(crate) struct Names {
    /// Lowercase stem and title to the file keys of notes.
    notes: HashMap<String, Vec<String>>,
    pub(crate) task_ids: HashMap<String, String>,
    /// `(folder, id or title)` of each task, the way `eco_tasks` finds blockers.
    pub(crate) siblings: HashMap<(String, String), String>,
    /// Lowercase file name and relative path of attachments.
    pub(crate) files: HashMap<String, String>,
    /// Lowercase file name, without extension, to the file keys of boards.
    pub(crate) boards: HashMap<String, Vec<String>>,
}

pub(crate) fn folder_of(file_key: &str) -> &str {
    file_key.rsplit_once('/').map_or("", |(dir, _)| dir)
}

impl Vault {
    pub(crate) fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let mut names = Names::default();
            let mut titles = Vec::new();
            for (file_key, entry) in &self.files {
                let note = match entry {
                    Entry::Note { record, .. } => record,
                    Entry::File(file) => {
                        let name = file.rel_path.rsplit('/').next().unwrap_or_default();
                        for name in [name, &file.rel_path] {
                            names
                                .files
                                .entry(name.to_lowercase())
                                .or_insert_with(|| file_key.clone());
                        }
                        continue;
                    }
                };
                let stem = note.stem().to_lowercase();
                let title = note.title().to_lowercase();
                if title != stem {
                    names.notes.entry(title).or_default().push(file_key.clone());
                }
                if let Some(task) = &note.task {
                    let folder = folder_of(file_key).to_string();
                    let id = task.id.as_str().to_string();
                    names
                        .task_ids
                        .entry(id.clone())
                        .or_insert_with(|| file_key.clone());
                    names
                        .siblings
                        .entry((folder.clone(), id))
                        .or_insert_with(|| file_key.clone());
                    titles.push(((folder, task.title.to_lowercase()), file_key.clone()));
                }
                names.notes.entry(stem).or_default().push(file_key.clone());
            }
            for (file_key, board) in &self.boards {
                let name = board.title().to_lowercase();
                names.boards.entry(name).or_default().push(file_key.clone());
            }
            // Ids go before titles.
            for (title, file_key) in titles {
                names.siblings.entry(title).or_insert(file_key);
            }
            names
        })
    }

    pub(crate) fn resolve_from_root(&self, text: &str, root: Option<usize>) -> Option<&NoteRecord> {
        let exact = link_target(text);
        let target = exact.to_lowercase();
        // `[[name.excalidraw]]` always means the board.
        if strip_board_ext(&target).is_some() && self.board_by_name(&target, root).is_some() {
            return None;
        }
        let (path, name) = match target.rsplit_once('/') {
            Some((_, name)) => (Some(target.as_str()), name),
            None => (None, target.as_str()),
        };
        self.names()
            .notes
            .get(name)?
            .iter()
            .filter_map(|k| self.note_at(k))
            .filter(|note| {
                path.is_none_or(|path| {
                    let rel = strip_note_ext(&note.rel_path).to_lowercase();
                    rel.strip_suffix(path)
                        .is_some_and(|head| head.is_empty() || head.ends_with('/'))
                })
            })
            .min_by_key(|note| {
                (
                    root.is_some_and(|r| r != note.root),
                    // Two projects may have a file of one name.
                    root.is_some_and(|r| {
                        let own = self.project_folder(r);
                        own.is_none() || own != self.project_folder(note.root)
                    }),
                    note.stem().to_lowercase() != name,
                    !exact.ends_with(note.stem()),
                    // The user's notes win over repo documentation of the same name.
                    self.roots.get(note.root).is_some_and(Root::is_docs),
                    note.root,
                    note.rel_path.len(),
                    &note.rel_path,
                )
            })
    }

    /// The note a `[[link]]` points to: title or file name without case, or a `folder/name` path.
    pub fn resolve_link(&self, text: &str) -> Option<NoteId> {
        self.resolve_from_root(text, None).map(|n| n.id.clone())
    }

    /// [`Vault::resolve_link`] as written inside `from`: its root wins.
    pub fn resolve_link_from(&self, text: &str, from: &NoteId) -> Option<NoteId> {
        let root = self.get(from).map(|n| n.root);
        self.resolve_from_root(text, root).map(|n| n.id.clone())
    }

    /// Other notes with a link that resolves to `id`.
    pub fn backlinks(&self, id: &NoteId) -> Vec<&NoteRecord> {
        self.notes()
            .filter(|note| &note.id != id)
            .filter(|note| {
                note.links.iter().any(|link| {
                    self.resolve_from_root(link, Some(note.root))
                        .is_some_and(|to| &to.id == id)
                })
            })
            .collect()
    }

    /// Lines of other notes where the title (or file name) appears as whole words outside links
    /// and code.
    pub fn unlinked_mentions(&self, id: &NoteId) -> Vec<Mention> {
        let Some(target) = self.get(id) else {
            return Vec::new();
        };
        let mut names = vec![target.title().to_lowercase(), target.stem().to_lowercase()];
        names.dedup();
        names.retain(|n| !n.trim().is_empty());
        let mut out = Vec::new();
        for note in self.notes().filter(|n| &n.id != id) {
            // Cheap rejection before masking.
            let lower = note.body().to_lowercase();
            if !names.iter().any(|n| lower.contains(n.as_str())) {
                continue;
            }
            let plain = parse::mask_links(&parse::mask_code(note.body())).to_lowercase();
            for (line, (masked, text)) in plain.lines().zip(note.body().lines()).enumerate() {
                if names.iter().any(|n| has_word(masked, n)) {
                    out.push(Mention {
                        id: note.id.clone(),
                        line,
                        text: text.to_string(),
                    });
                }
            }
        }
        out
    }

    /// Notes with the tag or one nested under it (`db` includes `db/sql`).
    pub fn by_tag(&self, tag: &str) -> Vec<&NoteRecord> {
        let tag = tag.trim_start_matches('#').to_lowercase();
        self.notes()
            .filter(|n| {
                n.tags.iter().any(|t| {
                    let t = t.to_lowercase();
                    t.strip_prefix(&tag)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                })
            })
            .collect()
    }

    pub fn by_kind(&self, kind: NoteKind) -> Vec<&NoteRecord> {
        self.notes().filter(|n| n.kind == kind).collect()
    }

    pub fn by_project(&self, project: &str) -> Vec<&NoteRecord> {
        let project = project.to_lowercase();
        self.notes()
            .filter(|n| {
                n.project
                    .as_ref()
                    .is_some_and(|p| p.to_lowercase() == project)
            })
            .collect()
    }

    /// Tags with the number of notes carrying each, by name.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for tag in self.notes().flat_map(|n| &n.tags) {
            counts
                .entry(tag.to_lowercase())
                .or_insert_with(|| (tag.clone(), 0))
                .1 += 1;
        }
        counts.into_values().collect()
    }

    /// Project names from `project:` and Selachi project roots, one spelling each.
    pub fn projects(&self) -> Vec<String> {
        self.project_names().into_values().collect()
    }

    /// Lowercase project name to the spelling shown.
    pub(crate) fn project_names(&self) -> BTreeMap<String, String> {
        let mounted = self.roots.iter().filter_map(|r| match &r.kind {
            crate::model::RootKind::SelachiProject { name } => Some(name),
            _ => None,
        });
        let mut out = BTreeMap::new();
        for name in mounted.chain(self.notes().filter_map(|n| n.project.as_ref())) {
            out.entry(name.to_lowercase())
                .or_insert_with(|| name.clone());
        }
        out
    }

    /// Fuzzy search over titles and bodies (`eco_notes::search`), best first.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&NoteRecord> {
        let notes: Vec<&NoteRecord> = self.notes().collect();
        eco_notes::search(notes.iter().map(|n| &n.doc), query)
            .into_iter()
            .take(limit)
            .map(|i| notes[i])
            .collect()
    }

    /// Checklist items of a note.
    pub fn tasks(&self, id: &NoteId) -> Vec<eco_notes::Task> {
        self.get(id)
            .map(|n| eco_notes::tasks(&n.doc))
            .unwrap_or_default()
    }
}

fn has_word(line: &str, word: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(part)
            && !line[at + word.len()..].chars().next().is_some_and(part)
    })
}

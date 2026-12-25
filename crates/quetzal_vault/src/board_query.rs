//! Queries over boards: finding them by name or text, and who links to whom.

use std::path::Path;

use eco_link::LinkUri;

use crate::boards::{BoardId, BoardRecord, EXTENSION};
use crate::links::{Incoming, LinkKind, LinkTarget};
use crate::model::{NoteId, Root, RootKind};
use crate::query::link_target;
use crate::scan::key;
use crate::vault::Vault;

pub(crate) const CANVAS_URI: &str = "quetzal://canvas/";

/// `name.excalidraw` without the extension, or `None` when it has none.
pub(crate) fn strip_board_ext(name: &str) -> Option<&str> {
    let (stem, ext) = name.rsplit_once('.')?;
    ext.eq_ignore_ascii_case(EXTENSION).then_some(stem)
}

/// The path of a `quetzal://canvas/` link, checked like a note's.
fn canvas_path(uri: &str) -> Option<String> {
    if !uri.starts_with(CANVAS_URI) {
        return None;
    }
    match uri.parse() {
        Ok(LinkUri::QuetzalCanvas { path }) => Some(path),
        _ => None,
    }
}

impl Vault {
    /// Every board, ordered by path.
    pub fn boards(&self) -> impl Iterator<Item = &BoardRecord> {
        self.boards.values()
    }

    pub fn board(&self, id: &BoardId) -> Option<&BoardRecord> {
        self.boards.values().find(|b| &b.id == id)
    }

    pub fn board_at(&self, path: &Path) -> Option<&BoardRecord> {
        self.boards.get(&key(path))
    }

    /// The root that holds `path`, indexed or not: the deepest mounted folder above it.
    pub fn root_of(&self, path: &Path) -> Option<usize> {
        crate::scan::owner(&self.roots, &key(path))
    }

    /// The board `quetzal://canvas/<path>` names from outside: among equals the one of
    /// `project` wins, then the vault's.
    pub fn board_in(&self, path: &str, project: Option<&str>) -> Option<&BoardRecord> {
        let root = project.and_then(|wanted| {
            self.roots.iter().position(|r| match &r.kind {
                RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => {
                    name.eq_ignore_ascii_case(wanted)
                }
                _ => false,
            })
        });
        let vault = self
            .roots
            .iter()
            .position(|r| matches!(r.kind, RootKind::Vault));
        self.board_by_name(path, root.or(vault))
    }

    /// What a board points at, each link once, with where it leads.
    pub fn board_links(&self, id: &BoardId) -> Vec<(String, LinkTarget)> {
        let Some(board) = self.board(id) else {
            return Vec::new();
        };
        board
            .links
            .iter()
            .map(|l| (l.clone(), self.board_links_target(l, board.root)))
            .collect()
    }

    /// The link a card or a note writes for a board.
    pub fn board_link(&self, id: &BoardId) -> Option<String> {
        let path = self.board(id)?.rel_path.clone();
        Some(LinkUri::QuetzalCanvas { path }.to_string())
    }

    /// A board by file name or `folder/name`, with or without extension; the root of the link
    /// wins.
    pub(crate) fn board_by_name(&self, text: &str, root: Option<usize>) -> Option<&BoardRecord> {
        let exact = link_target(text);
        let exact = strip_board_ext(&exact).unwrap_or(&exact);
        let target = exact.to_lowercase();
        let (path, name) = match target.rsplit_once('/') {
            Some((_, name)) => (Some(target.as_str()), name),
            None => (None, target.as_str()),
        };
        self.names()
            .boards
            .get(name)?
            .iter()
            .filter_map(|k| self.boards.get(k))
            .filter(|board| {
                path.is_none_or(|path| {
                    let rel = board.rel_path.to_lowercase();
                    let rel = strip_board_ext(&rel).unwrap_or(&rel);
                    rel.strip_suffix(path)
                        .is_some_and(|head| head.is_empty() || head.ends_with('/'))
                })
            })
            .min_by_key(|board| {
                (
                    root.is_some_and(|r| r != board.root),
                    root.is_some_and(|r| {
                        let own = self.project_folder(r);
                        own.is_none() || own != self.project_folder(board.root)
                    }),
                    !exact.ends_with(board.title()),
                    self.roots.get(board.root).is_some_and(Root::is_docs),
                    board.root,
                    board.rel_path.len(),
                    &board.rel_path,
                )
            })
    }

    /// The board that `[[name]]`, `name.excalidraw` or `quetzal://canvas/<path>` points to,
    /// as written in root `from_root`. It does not look at notes: for a `[[name]]` ask
    /// [`Vault::resolve_link`] first.
    pub fn resolve_board(&self, text: &str, from_root: Option<usize>) -> Option<&BoardRecord> {
        let text = text.trim();
        if text.starts_with(CANVAS_URI) {
            return self.board_by_name(&canvas_path(text)?, from_root);
        }
        self.board_by_name(text, from_root)
    }

    /// Boards with a link that `leads` to what is asked. `names` are the lowercase words one of
    /// which such a link has to contain: only those links are resolved.
    fn boards_where(
        &self,
        names: &[String],
        leads: impl Fn(&LinkTarget) -> bool,
    ) -> Vec<&BoardRecord> {
        self.boards
            .values()
            .filter(|board| {
                board.links.iter().any(|link| {
                    let lower = link.to_lowercase();
                    names.iter().any(|n| lower.contains(n.as_str()))
                        && leads(&self.resolve_at(board.root, None, LinkKind::Enlaza, link))
                })
            })
            .collect()
    }

    /// Boards that point at a note, task, plan or document.
    pub fn boards_linking(&self, id: &NoteId) -> Vec<&BoardRecord> {
        let Some(note) = self.get(id) else {
            return Vec::new();
        };
        let mut names = vec![note.stem().to_lowercase(), note.title().to_lowercase()];
        names.extend(note.task.iter().map(|t| t.id.as_str().to_string()));
        names.push("quetzal://".to_string());
        self.boards_where(&names, |to| matches!(to, LinkTarget::Note(n) if n == id))
    }

    /// Other boards that point at a board.
    pub fn boards_linking_board(&self, id: &BoardId) -> Vec<&BoardRecord> {
        let Some(board) = self.board(id) else {
            return Vec::new();
        };
        let names = [board.title().to_lowercase(), CANVAS_URI.to_string()];
        let path = board.path();
        let mut out =
            self.boards_where(&names, |to| matches!(to, LinkTarget::File(p) if p == path));
        out.retain(|b| &b.id != id);
        out
    }

    /// Boards that hold a `dronte://`, `selachi://` or `quetzal://` URI as written.
    pub fn boards_linking_uri(&self, uri: &str) -> Vec<&BoardRecord> {
        let wanted = uri.trim_end_matches('/');
        self.boards
            .values()
            .filter(|b| b.links.iter().any(|l| l.trim_end_matches('/') == wanted))
            .collect()
    }

    /// Notes that link to a board.
    pub fn board_linked_from(&self, id: &BoardId) -> Vec<Incoming> {
        let Some(board) = self.board(id) else {
            return Vec::new();
        };
        let names = [board.title().to_lowercase(), "quetzal://".to_string()];
        let mut out = Vec::new();
        for note in self.notes() {
            for (kind, text) in self.raw_links(note) {
                let lower = text.to_lowercase();
                if names.iter().any(|n| lower.contains(n.as_str()))
                    && matches!(self.resolve(note, kind, &text),
                        LinkTarget::File(p) if p == board.path())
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

    /// Boards matching the query: the ones whose name matches first, then by content.
    pub fn search_boards(&self, query: &str, limit: usize) -> Vec<&BoardRecord> {
        let boards: Vec<&BoardRecord> = self.boards.values().collect();
        let titles: Vec<eco_notes::Note> = boards
            .iter()
            .map(|b| eco_notes::Note {
                title: b.title().to_string(),
                pinned: false,
                body: String::new(),
                path: Default::default(),
            })
            .collect();
        let mut found = eco_notes::search(&titles, query);
        let mut named = vec![false; boards.len()];
        for &i in &found {
            named[i] = true;
        }
        if found.len() < limit {
            let rest = eco_notes::search(boards.iter().map(|b| &b.doc), query);
            found.extend(rest.into_iter().filter(|&i| !named[i]));
        }
        found.into_iter().take(limit).map(|i| boards[i]).collect()
    }
}

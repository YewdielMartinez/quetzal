//! Keeping the links of boards after a note is renamed. Only `link`, `[[links]]` in texts and
//! the title of cards are written, through `eco_canvas`, and only when asked: the app does not
//! ask for a board with unsaved changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eco_canvas::store::{self, Snapshot};
use eco_canvas::{CanvasError, Command, Editor, Kind, Scene};
use eco_link::LinkUri;

use crate::links::{LinkKind, LinkTarget};
use crate::model::NoteId;
use crate::query::strip_note_ext;
use crate::rename::Names;
use crate::scope;
use crate::vault::Vault;

/// Boards that link to a renamed note.
#[derive(Debug, Clone)]
pub struct BoardRewrite {
    /// The ones [`BoardRewrite::rewrite`] may write.
    pub boards: Vec<PathBuf>,
    /// Ones that link to it but are read-only or repository documentation: left alone.
    pub skipped: Vec<PathBuf>,
    plans: HashMap<PathBuf, Plan>,
}

/// What [`BoardRewrite::rewrite`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardOutcome {
    Rewritten,
    /// Nothing to do.
    Unchanged,
    /// The file changed on disk meanwhile; it was not written.
    Changed,
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Plan {
    /// The `[[names]]` that reached the target from this board.
    pub(crate) names: Vec<Names>,
    /// The new spelling of a bare name that would now reach another note.
    pub(crate) qualified: Option<String>,
    /// The app links that reached it, and what each becomes.
    pub(crate) uris: HashMap<String, String>,
    /// Every link that reached it: the cards with one of these show its title.
    pub(crate) cards: HashSet<String>,
    pub(crate) old_title: String,
    pub(crate) new_title: String,
}

/// The boards that link to a note, noted before it moves.
pub(crate) struct Linking {
    /// Path, root and the links that reach the note.
    found: Vec<(PathBuf, usize, Vec<String>)>,
    old_title: String,
}

impl Vault {
    pub(crate) fn boards_before_rename(&self, id: &NoteId) -> Linking {
        let old_title = self.get(id).map(|n| n.title().to_string());
        let to = LinkTarget::Note(id.clone());
        let found = self
            .boards_linking(id)
            .into_iter()
            .map(|board| {
                let links = board
                    .links
                    .iter()
                    .filter(|l| self.resolve_at(board.root, None, LinkKind::Enlaza, l) == to)
                    .cloned()
                    .collect();
                (board.path().to_path_buf(), board.root, links)
            })
            .collect();
        Linking {
            found,
            old_title: old_title.unwrap_or_default(),
        }
    }

    pub(crate) fn boards_after_rename(
        &self,
        linking: Linking,
        renamed: &NoteId,
        stem: &str,
    ) -> Option<BoardRewrite> {
        let note = self.get(renamed)?;
        let mut out = BoardRewrite::empty();
        for (path, root, links) in linking.found {
            if self.roots[root].read_only || scope::is_protected(&self.roots, &path) {
                out.skipped.push(path);
                continue;
            }
            let mut plan = Plan {
                old_title: linking.old_title.clone(),
                new_title: note.title().to_string(),
                ..Plan::default()
            };
            let mut old = HashSet::new();
            for link in &links {
                match link.parse::<LinkUri>() {
                    Ok(LinkUri::QuetzalNote { path: was }) => {
                        let now = if strip_note_ext(&was) == was {
                            strip_note_ext(&note.rel_path)
                        } else {
                            &note.rel_path
                        };
                        let now = LinkUri::QuetzalNote { path: now.into() };
                        plan.uris.insert(link.clone(), now.to_string());
                    }
                    // A task id survives the rename.
                    _ if link.starts_with("[[") => {
                        let name = Vault::asked(link);
                        if note.task().is_none_or(|t| t.id.as_str() != name) {
                            old.insert(name);
                        }
                    }
                    _ => {}
                }
            }
            plan.cards = links.into_iter().collect();
            let ambiguous = self
                .resolve_from_root(stem, Some(root))
                .is_none_or(|n| &n.id != renamed);
            plan.qualified = ambiguous.then(|| strip_note_ext(&note.rel_path).to_string());
            plan.names = vec![Names {
                old,
                renamed: renamed.clone(),
                stem: stem.to_string(),
            }];
            out.add(path, plan);
        }
        out.filled()
    }
}

impl BoardRewrite {
    pub(crate) fn empty() -> Self {
        Self {
            boards: Vec::new(),
            skipped: Vec::new(),
            plans: HashMap::new(),
        }
    }

    pub(crate) fn add(&mut self, board: PathBuf, plan: Plan) {
        self.boards.push(board.clone());
        self.plans.insert(board, plan);
    }

    /// `None` when there is no board to say anything about.
    pub(crate) fn filled(self) -> Option<Self> {
        (!self.boards.is_empty() || !self.skipped.is_empty()).then_some(self)
    }

    /// What [`BoardRewrite::rewrite`] would change in `scene`, the content of `board`: for a
    /// board that is open, to apply it in memory instead of writing under it.
    pub fn commands(&self, board: &Path, scene: &Scene) -> Vec<Command> {
        self.plans
            .get(board)
            .map_or_else(Vec::new, |plan| plan.commands(scene))
    }

    /// Rewrites one of [`BoardRewrite::boards`]. Reads and writes the file, without the index:
    /// call it off the UI thread and without any lock on the [`Vault`]. Locked elements stay.
    pub fn rewrite(&self, board: &Path) -> BoardOutcome {
        let Some(plan) = self.plans.get(board) else {
            return BoardOutcome::Unchanged;
        };
        match store::load(board) {
            Ok((scene, seen)) => plan.write(board, scene, &seen),
            Err(e) => BoardOutcome::Failed(e.to_string()),
        }
    }
}

impl Plan {
    fn text(&self, text: &str) -> String {
        self.names.iter().fold(text.to_string(), |text, names| {
            names.wiki(&text, &text, self.qualified.as_deref())
        })
    }

    fn commands(&self, scene: &Scene) -> Vec<Command> {
        let mut out = Vec::new();
        for element in scene.elements() {
            if let Some(link) = &element.link {
                let trimmed = link.trim();
                let new = match self.uris.get(trimmed) {
                    Some(uri) => uri.clone(),
                    None if trimmed.starts_with("[[") => self.text(link),
                    None => link.clone(),
                };
                if &new != link {
                    out.push(Command::SetLink {
                        id: element.id.clone(),
                        link: Some(new),
                    });
                }
            }
            let Kind::Text(t) = &element.kind else {
                continue;
            };
            let card = t
                .container
                .as_ref()
                .and_then(|id| scene.get(id))
                .filter(|c| {
                    c.link
                        .as_ref()
                        .is_some_and(|l| self.cards.contains(l.trim()))
                        && c.to_value()["customData"]["quetzal"]["card"].is_number()
                });
            let (text, original) = if card.is_some() && t.original == self.old_title {
                (self.new_title.clone(), self.new_title.clone())
            } else {
                let original = self.text(&t.original);
                let mut text = self.text(&t.text);
                // A link split by wrapping is only found in what was typed.
                if text == t.text && original != t.original {
                    text.clone_from(&original);
                }
                (text, original)
            };
            if original != t.original {
                out.push(Command::SetText {
                    id: element.id.clone(),
                    text,
                    original: Some(original),
                    size: [element.rect.w, element.rect.h],
                });
            }
        }
        out
    }

    /// Compare-and-save of the scene read with `seen`.
    fn write(&self, path: &Path, scene: Scene, seen: &Snapshot) -> BoardOutcome {
        let commands = self.commands(&scene);
        if commands.is_empty() {
            return BoardOutcome::Unchanged;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let mut editor = Editor::new(scene, now.as_nanos() as u64);
        editor.set_now(now.as_millis() as u64);
        match editor.apply(Command::Batch(commands)) {
            Ok(change) if change.touched.is_empty() => return BoardOutcome::Unchanged,
            Ok(_) => {}
            Err(e) => return BoardOutcome::Failed(e.to_string()),
        }
        match store::save(path, seen, editor.scene()) {
            Ok(_) => BoardOutcome::Rewritten,
            Err(CanvasError::Changed) => BoardOutcome::Changed,
            Err(e) => BoardOutcome::Failed(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_written_meanwhile_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.excalidraw");
        let board =
            r#"{"type":"excalidraw","elements":[{"id":"a","type":"rectangle","link":"old"}]}"#;
        std::fs::write(&path, board).unwrap();
        let (scene, seen) = store::load(&path).unwrap();
        let theirs = board.replace("old", "theirs");
        std::fs::write(&path, &theirs).unwrap();
        let plan = Plan {
            uris: [("old".to_string(), "new".to_string())].into(),
            ..Plan::default()
        };
        assert_eq!(plan.write(&path, scene, &seen), BoardOutcome::Changed);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs);
    }
}

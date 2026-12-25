//! Keeping the links to a board after it is renamed: notes are rewritten here, boards through the
//! [`BoardRewrite`] returned, like after renaming a note.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use eco_link::LinkUri;

use crate::board_query::{strip_board_ext, CANVAS_URI};
use crate::board_rewrite::{BoardRewrite, Plan};
use crate::links::LinkTarget;
use crate::model::NoteId;
use crate::parse;
use crate::rename::Names;
use crate::scope;
use crate::vault::Vault;

/// What pointed at a board, noted before it moves.
#[derive(Debug, Default)]
pub struct LinksToBoard {
    old: PathBuf,
    title: String,
    /// Each note and the links of it that reach the board.
    notes: Vec<(NoteId, Vec<String>)>,
    /// Path, root and links of each board that does.
    boards: Vec<(PathBuf, usize, Vec<String>)>,
}

/// What [`Vault::follow_board_rename`] did.
#[derive(Debug, Default)]
pub struct BoardRenamed {
    /// Notes rewritten.
    pub updated: usize,
    /// Notes that keep the old link: read-only, repository documentation or unwritable.
    pub left: usize,
    /// The boards to rewrite, off the UI thread and without the vault.
    pub boards: Option<BoardRewrite>,
}

/// The new spelling of every old link.
struct Spelling {
    /// For names written without and with the `.excalidraw` extension.
    names: [Names; 2],
    uris: HashMap<String, String>,
}

/// Replaces `old` where it is a whole link, not the start of a longer one.
fn replace_uri(text: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(old) {
        let after = &rest[at + old.len()..];
        let ends = after
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || ")]>\"'|,".contains(c));
        out.push_str(&rest[..at]);
        out.push_str(if ends { new } else { old });
        rest = after;
    }
    out.push_str(rest);
    out
}

impl Vault {
    /// The notes and boards that point at the board at `path`. Call it before the file moves.
    pub fn links_to_board(&self, path: &Path) -> LinksToBoard {
        let Some(board) = self.board_at(path) else {
            return LinksToBoard::default();
        };
        let id = board.id.clone();
        let mut notes: Vec<(NoteId, Vec<String>)> = Vec::new();
        for incoming in self.board_linked_from(&id) {
            match notes.iter_mut().find(|(n, _)| n == &incoming.from) {
                Some((_, links)) => links.push(incoming.text),
                None => notes.push((incoming.from, vec![incoming.text])),
            }
        }
        let to = LinkTarget::File(board.path().to_path_buf());
        let boards = self
            .boards_linking_board(&id)
            .into_iter()
            .map(|from| {
                let links = from
                    .links
                    .iter()
                    .filter(|l| self.board_links_target(l, from.root) == to)
                    .cloned()
                    .collect();
                (from.path().to_path_buf(), from.root, links)
            })
            .collect();
        LinksToBoard {
            old: board.path().to_path_buf(),
            title: board.title().to_string(),
            notes,
            boards,
        }
    }

    /// The board is now at `new`: indexes it, rewrites the notes that pointed at it and says what
    /// to rewrite in boards.
    pub fn follow_board_rename(&mut self, linking: LinksToBoard, new: &Path) -> BoardRenamed {
        let mut done = BoardRenamed::default();
        self.apply_changes(&[linking.old.clone(), new.to_path_buf()]);
        let Some(board) = self.board_at(new) else {
            return done;
        };
        let (title, rel) = (board.title().to_string(), board.rel_path.clone());
        let id = board.id.clone();
        let all = linking.notes.iter().flat_map(|(_, l)| l);
        let spelling = self.spelling(
            all.chain(linking.boards.iter().flat_map(|b| &b.2)),
            &id,
            &title,
            &rel,
        );
        for (note, links) in &linking.notes {
            match self.rewrite_board_links(note, links, &spelling) {
                Ok(true) => done.updated += 1,
                Ok(false) => {}
                Err(()) => done.left += 1,
            }
        }
        let mut rewrite = BoardRewrite::empty();
        for (path, root, links) in linking.boards {
            // The renamed board may link to itself.
            let path = if path == linking.old {
                new.to_path_buf()
            } else {
                path
            };
            if self.roots()[root].read_only || scope::is_protected(self.roots(), &path) {
                rewrite.skipped.push(path);
                continue;
            }
            let plan = Plan {
                names: spelling.names.to_vec(),
                qualified: None,
                uris: spelling.uris.clone(),
                cards: links.into_iter().collect(),
                old_title: linking.title.clone(),
                new_title: title.clone(),
            };
            rewrite.add(path, plan);
        }
        done.boards = rewrite.filled();
        done
    }

    fn spelling<'a>(
        &self,
        links: impl Iterator<Item = &'a String>,
        id: &crate::BoardId,
        title: &str,
        rel: &str,
    ) -> Spelling {
        // A bare name that now means something else is spelled with its path.
        let bare = self
            .resolve_board(title, self.board(id).map(|b| b.root))
            .is_some_and(|b| &b.id == id)
            && self.resolve_link(title).is_none();
        let path = strip_board_ext(rel).unwrap_or(rel);
        let mut names = [HashSet::new(), HashSet::new()];
        let mut uris = HashMap::new();
        for link in links {
            if link.starts_with(CANVAS_URI) {
                let extended = strip_board_ext(link).is_some();
                let target = if extended { rel } else { path };
                let uri = LinkUri::QuetzalCanvas {
                    path: target.to_string(),
                };
                uris.insert(link.clone(), uri.to_string());
            } else if !link.contains("://") {
                let name = Vault::asked(link);
                let extended = strip_board_ext(&name).is_some();
                names[usize::from(extended)].insert(name);
            }
        }
        let [plain, extended] = names;
        let spelled = |old: HashSet<String>, stem: String| Names {
            old,
            renamed: NoteId(String::new()),
            stem,
        };
        let extension = &rel[path.len()..];
        Spelling {
            names: [
                spelled(plain, if bare { title } else { rel }.to_string()),
                spelled(extended, format!("{title}{extension}")),
            ],
            uris,
        }
    }

    /// `Ok(true)` when the file changed, `Err` when it keeps the old links.
    fn rewrite_board_links(
        &mut self,
        id: &NoteId,
        links: &[String],
        spelling: &Spelling,
    ) -> Result<bool, ()> {
        let note = self.editable(id).map_err(|_| ())?;
        let (root, rel, path) = (note.root, note.rel_path.clone(), note.path().to_path_buf());
        if scope::is_protected(self.roots(), &path) {
            return Err(());
        }
        for _ in 0..3 {
            let raw = fs::read_to_string(&path).map_err(|_| ())?;
            let mut text = raw.clone();
            for names in &spelling.names {
                let (_, body) = parse::split(&text);
                let front = &text[..text.len() - body.len()];
                text = format!(
                    "{}{}",
                    names.wiki(front, front, None),
                    names.wiki(body, &parse::mask_code(body), None)
                );
            }
            for link in links {
                if let Some(new) = spelling.uris.get(link) {
                    text = replace_uri(&text, link, new);
                }
            }
            if text == raw {
                return Ok(false);
            }
            if eco_tasks::replace_if_unchanged(&path, &raw, &text).map_err(|_| ())? {
                self.reload(root, &rel);
                return Ok(true);
            }
        }
        Err(())
    }
}

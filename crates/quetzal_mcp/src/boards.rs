//! Where a finished task goes. With several boards, the strictest: one that asks for review wins.

use eco_tasks::{Board, OnFinish};
use quetzal_vault::{NoteKind, Root, RootKind};

use crate::session::{open, Scope, World};

/// The board rules for the tasks of `scope`. Only `on_finish` matters to the store.
pub fn strictest(world: &World, scope: &Scope) -> Result<Board, String> {
    let mut roots: Vec<Root> = world
        .safe_roots()
        .into_iter()
        .filter(|r| !r.is_docs() && !matches!(r.kind, RootKind::SelachiProject { .. }))
        .collect();
    let mut own_root = None;
    let project_id = match scope {
        Scope::Project(p) => {
            // Its own notes even when only a worktree of it is mounted.
            let notes = crate::paths::plain_dir(&p.dir, &[".selachi", "notes"])?;
            own_root = Some(roots.len());
            let kind = RootKind::SelachiProject {
                name: p.name.clone(),
            };
            roots.push(Root::new(notes, kind));
            p.id()
        }
        Scope::Personal => None,
    };
    let vault = open(roots)?;
    let mut done = false;
    for note in vault.by_kind(NoteKind::Board) {
        // An agent can put files here, so they are never boards.
        if note
            .rel_path
            .split('/')
            .any(|p| p.eq_ignore_ascii_case("adjuntos"))
        {
            continue;
        }
        let own = own_root == Some(note.root);
        // Unreadable asks for review, like an unknown `on-finish`.
        let Ok(board) = Board::read(note.path()) else {
            return Ok(Board::default());
        };
        let named = board.filter.project.as_deref();
        let matches = named.is_some_and(|n| {
            n.to_lowercase() == scope.label().to_lowercase() || Some(n) == project_id.as_deref()
        });
        // A general board applies to a project but cannot replace the project's own.
        let general = named.is_none() && !own;
        if !(own || matches || general) {
            continue;
        }
        if board.on_finish == OnFinish::Review {
            return Ok(Board::default());
        }
        done |= own || matches || matches!(scope, Scope::Personal);
    }
    Ok(Board {
        on_finish: if done {
            OnFinish::Done
        } else {
            OnFinish::Review
        },
        ..Board::default()
    })
}

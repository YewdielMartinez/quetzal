//! `quetzal_vault`: the in-memory index of a notes vault plus mounted folders. No UI.
//!
//! * [`Vault::open`] scans the [`Root`]s. `.md` and `.txt` files are notes, anything else is an
//!   [`Attachment`]. Hidden folders (except `.selachi/notes`), `target`, `node_modules`, hidden
//!   files, `*.tmp` and symlinks/junctions are skipped. When roots nest, a file belongs to the
//!   deepest one, so it is indexed once.
//! * A note's title is its front-matter `title`, else the file name. [`NoteId`] is the root path
//!   plus the relative path, so it survives restarts and changes when the file moves.
//! * Queries: [`Vault::notes`], [`Vault::get`], [`Vault::backlinks`],
//!   [`Vault::unlinked_mentions`], [`Vault::by_tag`], [`Vault::by_kind`], [`Vault::by_project`],
//!   [`Vault::tags`], [`Vault::projects`], [`Vault::search`], [`Vault::resolve_link`],
//!   [`Vault::tasks`] and [`Vault::to_graph`].
//! * Writes: [`Vault::create_note`], [`Vault::save`], [`Vault::rename`], [`Vault::delete`]. They
//!   are atomic per file, keep the front matter byte for byte and fail with
//!   [`VaultError::ReadOnly`] on read-only roots. They update the index, so the watcher event that
//!   follows reports no change.
//! * Tasks, boards and plans are notes with a [`NoteKind`]; a task carries its `eco_tasks`
//!   fields ([`NoteRecord::task`]). Files that cannot be used as written are [`Vault::problems`].
//! * [`RootKind::ProjectDocs`] mounts a repository's `README.md`, `CLAUDE.md`, `AGENTS.md` and
//!   `docs/`, honouring `.gitignore` and never following links. **Front matter is never added to
//!   a repo file**: [`Vault::save`], [`Vault::create_note`] and [`Vault::add_front_matter`]
//!   enforce it. Their links and review state live in `.selachi/notes/revisiones/`
//!   ([`Vault::add_document_link`], [`Vault::set_review`], [`Vault::review_state`]).
//! * Whiteboards: [`Vault::boards`], [`Vault::search_boards`], [`Vault::boards_linking`],
//!   [`Vault::resolve_board`], live cards with [`Vault::card`] and, after a rename,
//!   [`Renamed::boards`]. The card format is documented in `boards.rs`.
//! * Typed links: [`Vault::links_of`], [`Vault::linked_from`], [`Vault::linked_from_uri`].
//! * Projects by id: [`Vault::project_index`].
//! * Updates: a [`VaultWatcher`] thread blocks on [`VaultWatcher::next_batch`] and hands each
//!   [`Batch`] to the owner of the vault, which calls [`Vault::apply`]. Nothing polls.
//! * The diary: [`Vault::day`], [`Vault::finished_tasks`] and [`Vault::days_with_note`].
//! * [`hosts`] finds the folders of Selachi and Dronte.
//!
//! Front matter, `[[links]]`, fuzzy search and tasks come from `eco_notes`. All calls are
//! synchronous: run them off the UI thread.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod board_json;
mod board_query;
mod board_rename;
mod board_rewrite;
mod boards;
mod card;
mod day;
mod error;
mod graph;
pub mod hosts;
mod links;
mod model;
mod parse;
mod problems;
mod projects;
mod query;
mod rename;
mod reviews;
mod scan;
mod scope;
mod vault;
mod watcher;
mod write;

pub use board_rename::{BoardRenamed, LinksToBoard};
pub use board_rewrite::{BoardOutcome, BoardRewrite};
pub use boards::{BoardId, BoardRecord};
pub use card::{Card, CardInfo, CardKind};
pub use day::{DayView, DoneTask};
pub use eco_project::ProjectId;
pub use eco_tasks::{PlanStatus, Problem, Task, TaskId};
pub use error::VaultError;
pub use links::{Incoming, Link, LinkKind, LinkTarget};
pub use model::{
    Attachment, ChangeSet, Mention, NoteId, NoteKind, NoteRecord, Renamed, Root, RootKind,
};
pub use projects::{ProjectIndex, ProjectLookup, ProjectRef};
pub use rename::{DocumentRewrite, RewriteOutcome};
pub use reviews::{Comment, ReviewState};
pub use vault::Vault;
pub use watcher::{Batch, VaultWatcher, WatchHandle};

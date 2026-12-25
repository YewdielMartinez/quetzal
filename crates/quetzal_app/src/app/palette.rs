//! The quick switcher / command palette and the full text search.

use std::path::{Path, PathBuf};

use gpui::{AppContext as _, Context, Entity, Focusable as _, Subscription, Task, Window};
use mk_ui::command_palette::fuzzy_match;
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{NoteId, NoteKind, Vault};

use super::{Nav, Panel, QuetzalApp, Section};
use crate::service;
use crate::tasks::TaskView;

const LIMIT: usize = 50;
/// Cards of each kind the picker shows.
const PER_KIND: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NewNote,
    GoNotes,
    GoPlans,
    Search,
    TogglePreview,
    ToggleSidebar,
    ToggleInspector,
    FocusMode,
    ToggleGraph,
    Theme,
    Mount,
    MountReadOnly,
    Settings,
    DailyNote,
    Capture,
    Release,
    OpenBoard,
    NewTask,
    MyTasks,
}

pub const COMMANDS: &[(Command, &str, &str)] = &[
    (Command::NewNote, "Nueva nota", "Ctrl+N"),
    (Command::GoNotes, "Ir a Notas", ""),
    (Command::GoPlans, "Ir a Planes", ""),
    (Command::Search, "Buscar en todas las notas", "Ctrl+Shift+F"),
    (Command::TogglePreview, "Alternar vista previa", "Ctrl+E"),
    (
        Command::ToggleSidebar,
        "Mostrar u ocultar la bóveda",
        "Ctrl+B",
    ),
    (
        Command::ToggleInspector,
        "Mostrar u ocultar la información",
        "Ctrl+Alt+B",
    ),
    (Command::FocusMode, "Modo enfoque", "Ctrl+Shift+E"),
    (Command::ToggleGraph, "Alternar grafo", "Ctrl+G"),
    (Command::DailyNote, "Abrir nota diaria", "Ctrl+Shift+D"),
    (Command::Capture, "Captura rápida", "Ctrl+Shift+J"),
    (Command::Release, "Resumen de versión", ""),
    (Command::OpenBoard, "Abrir tablero", "Ctrl+Shift+T"),
    (Command::NewTask, "Nueva tarea", "Ctrl+Shift+N"),
    (Command::MyTasks, "Mis tareas", ""),
    (Command::Theme, "Cambiar tema", ""),
    (Command::Settings, "Configuración", "Ctrl+,"),
    (Command::Mount, "Montar carpeta…", ""),
    (
        Command::MountReadOnly,
        "Montar carpeta de solo lectura…",
        "",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Switcher,
    Search,
    /// What a new card of the board is about.
    Card,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Note(NoteId),
    /// A whiteboard; `find` is what to centre on inside it.
    Board {
        path: PathBuf,
        find: Option<String>,
    },
    Command(Command),
    /// A card for a note, task, plan or document.
    CardNote(NoteId),
    /// A card for a whiteboard.
    CardBoard(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub choice: Choice,
    pub label: String,
    pub detail: String,
    /// Matched bytes of `label`.
    pub positions: Vec<usize>,
}

/// One note as the switcher sees it.
#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub(crate) id: NoteId,
    pub(crate) title: String,
    pub(crate) kind: NoteKind,
    rel_path: String,
}

/// One whiteboard as the switcher and the card picker see it.
#[derive(Debug, Clone)]
pub struct BoardEntry {
    path: PathBuf,
    title: String,
    rel_path: String,
}

pub struct Palette {
    pub kind: PaletteKind,
    pub input: Entity<TextField>,
    pub hits: Vec<Hit>,
    task: Option<Task<()>>,
    _subscription: Subscription,
}

pub fn index_of(vault: &Vault) -> Vec<IndexEntry> {
    vault
        .notes()
        .map(|n| IndexEntry {
            id: n.id.clone(),
            title: n.title().to_string(),
            kind: n.kind,
            rel_path: n.rel_path.clone(),
        })
        .collect()
}

pub fn boards_of(vault: &Vault) -> Vec<BoardEntry> {
    vault
        .boards()
        .map(|b| BoardEntry {
            path: b.path().to_path_buf(),
            title: b.title().to_string(),
            rel_path: b.rel_path.clone(),
        })
        .collect()
}

/// Boards whose name or path matches, best first.
fn board_hits(boards: &[BoardEntry], query: &str, choice: impl Fn(PathBuf) -> Choice) -> Vec<Hit> {
    let mut hits: Vec<(i32, Hit)> = boards
        .iter()
        .filter_map(|entry| {
            let (score, positions) = match fuzzy_match(query, &entry.title) {
                Some(m) => (m.score + 1, m.positions),
                None => (fuzzy_match(query, &entry.rel_path)?.score, Vec::new()),
            };
            let hit = Hit {
                choice: choice(entry.path.clone()),
                label: entry.title.clone(),
                detail: entry.rel_path.clone(),
                positions,
            };
            Some((score, hit))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
    hits.truncate(LIMIT);
    hits.into_iter().map(|(_, h)| h).collect()
}

/// What can be made a card: notes, tasks, plans, documents and other boards, each kind together.
pub fn pick_cards(
    index: &[IndexEntry],
    boards: &[BoardEntry],
    open: Option<&Path>,
    query: &str,
) -> Vec<Hit> {
    let query = query.trim();
    let mut notes: Vec<(i32, NoteKind, Hit)> = index
        .iter()
        .filter_map(|entry| {
            let (score, positions) = match fuzzy_match(query, &entry.title) {
                Some(m) => (m.score + 1, m.positions),
                None => (fuzzy_match(query, &entry.rel_path)?.score, Vec::new()),
            };
            let hit = Hit {
                choice: Choice::CardNote(entry.id.clone()),
                label: entry.title.clone(),
                detail: entry.rel_path.clone(),
                positions,
            };
            Some((score, entry.kind, hit))
        })
        .collect();
    notes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.label.cmp(&b.2.label)));
    // A few of each, so no kind hides the others.
    let per_kind = |wanted: &[NoteKind]| {
        notes
            .iter()
            .filter(|n| wanted.contains(&n.1) || (wanted.is_empty() && plain(n.1)))
            .take(PER_KIND)
            .map(|n| n.2.clone())
            .collect::<Vec<_>>()
    };
    let others: Vec<BoardEntry> = boards
        .iter()
        .filter(|b| Some(b.path.as_path()) != open)
        .cloned()
        .collect();
    let mut out = per_kind(&[]);
    out.extend(per_kind(&[NoteKind::Task]));
    out.extend(per_kind(&[NoteKind::Plan]));
    out.extend(per_kind(&[NoteKind::Document]));
    out.extend(
        board_hits(&others, query, Choice::CardBoard)
            .into_iter()
            .take(PER_KIND),
    );
    out
}

fn plain(kind: NoteKind) -> bool {
    !matches!(kind, NoteKind::Task | NoteKind::Plan | NoteKind::Document)
}

/// Notes and commands matching `query`, best first. A `>` prefix keeps only commands.
pub fn switch(index: &[IndexEntry], query: &str) -> Vec<Hit> {
    let (query, only_commands) = match query.trim_start().strip_prefix('>') {
        Some(rest) => (rest.trim(), true),
        None => (query.trim(), false),
    };
    let mut hits: Vec<(i32, Hit)> = Vec::new();
    if !only_commands {
        for entry in index {
            let (score, positions) = match fuzzy_match(query, &entry.title) {
                Some(m) => (m.score + 1, m.positions),
                None => match fuzzy_match(query, &entry.rel_path) {
                    Some(m) => (m.score, Vec::new()),
                    None => continue,
                },
            };
            hits.push((
                score,
                Hit {
                    choice: Choice::Note(entry.id.clone()),
                    label: entry.title.clone(),
                    detail: entry.rel_path.clone(),
                    positions,
                },
            ));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
    hits.truncate(LIMIT);
    let commands = COMMANDS.iter().filter_map(|(command, label, keys)| {
        let m = fuzzy_match(query, label)?;
        Some(Hit {
            choice: Choice::Command(*command),
            label: (*label).to_string(),
            detail: (*keys).to_string(),
            positions: m.positions,
        })
    });
    hits.into_iter().map(|(_, h)| h).chain(commands).collect()
}

/// The first line with any word of the query, else the first line with text.
pub fn snippet(body: &str, query: &str) -> String {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let lines = || body.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines()
        .find(|l| {
            let lower = l.to_lowercase();
            words.iter().any(|w| lower.contains(w.as_str()))
        })
        .or_else(|| lines().next())
        .unwrap_or("");
    line.chars().take(120).collect()
}

/// The notes that match, then the boards.
fn search(vault: &Vault, query: &str) -> Vec<Hit> {
    let positions = |title: &str| fuzzy_match(query, title).map_or_else(Vec::new, |m| m.positions);
    let notes = vault.search(query, LIMIT).into_iter().map(|n| Hit {
        choice: Choice::Note(n.id.clone()),
        label: n.title().to_string(),
        detail: snippet(n.body(), query),
        positions: positions(n.title()),
    });
    let boards = vault.search_boards(query, LIMIT).into_iter().map(|b| {
        let lower = b.text().to_lowercase();
        let said = query
            .split_whitespace()
            .any(|w| lower.contains(&w.to_lowercase()));
        Hit {
            choice: Choice::Board {
                path: b.path().to_path_buf(),
                find: said.then(|| query.to_string()),
            },
            label: b.title().to_string(),
            detail: if said {
                snippet(b.text(), query)
            } else {
                b.rel_path.clone()
            },
            positions: positions(b.title()),
        }
    });
    notes.chain(boards).collect()
}

impl QuetzalApp {
    pub fn open_palette(&mut self, kind: PaletteKind, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = match kind {
            PaletteKind::Switcher => "Abrir nota o comando…",
            PaletteKind::Search => "Buscar en todas las notas…",
            PaletteKind::Card => "Tarjeta de nota, tarea, plan o pizarra…",
        };
        let input = self.new_field(placeholder, cx);
        let subscription = cx.subscribe(&input, |app, _, event, cx| {
            if matches!(event, TextFieldEvent::Changed) {
                app.refresh_palette(cx);
            }
        });
        window.focus(&input.focus_handle(cx));
        self.dialog = None;
        self.palette = Some(Palette {
            kind,
            input,
            hits: Vec::new(),
            task: None,
            _subscription: subscription,
        });
        self.refresh_palette(cx);
    }

    /// The kind of a note the picker lists.
    pub(crate) fn index_kind(&self, id: &NoteId) -> NoteKind {
        self.index
            .iter()
            .find(|e| &e.id == id)
            .map_or(NoteKind::Note, |e| e.kind)
    }

    pub fn close_palette(&mut self, cx: &mut Context<Self>) {
        self.palette = None;
        cx.notify();
    }

    pub(crate) fn refresh_palette(&mut self, cx: &mut Context<Self>) {
        let shared = self.service.as_ref().map(|s| s.shared());
        let Some(palette) = &mut self.palette else {
            return;
        };
        let query = palette.input.read(cx).text().to_string();
        match palette.kind {
            PaletteKind::Switcher => {
                let mut hits = switch(&self.index, &query);
                if !query.trim_start().starts_with('>') {
                    let boards = board_hits(&self.board_index, query.trim(), |path| {
                        Choice::Board { path, find: None }
                    });
                    let commands = hits
                        .iter()
                        .position(|h| matches!(h.choice, Choice::Command(_)))
                        .unwrap_or(hits.len());
                    hits.splice(commands..commands, boards);
                }
                palette.hits = hits;
            }
            PaletteKind::Card => {
                let open = self.canvas.view.read(cx).path().map(Path::to_path_buf);
                palette.hits = pick_cards(&self.index, &self.board_index, open.as_deref(), &query);
            }
            PaletteKind::Search => {
                let Some(shared) = shared.filter(|_| !query.trim().is_empty()) else {
                    palette.hits.clear();
                    palette.task = None;
                    cx.notify();
                    return;
                };
                let work =
                    cx.background_spawn(async move { search(&service::read(&shared), &query) });
                // Replacing the task drops the results of older queries.
                palette.task = Some(cx.spawn(async move |this, cx| {
                    let hits = work.await;
                    let _ = this.update(cx, |app, cx| {
                        if let Some(palette) = &mut app.palette {
                            palette.hits = hits;
                            cx.notify();
                        }
                    });
                }));
            }
        }
        cx.notify();
    }

    pub fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        match choice {
            Choice::Note(id) => self.open_note(&id, window, cx),
            Choice::Board { path, find } => {
                self.open_canvas(path, window, cx);
                if let Some(find) = find {
                    self.canvas
                        .view
                        .update(cx, |view, cx| view.reveal(&find, cx));
                }
            }
            Choice::CardNote(id) => self.insert_note_card(&id, window, cx),
            Choice::CardBoard(path) => self.insert_board_card(&path, window, cx),
            Choice::Command(command) => self.run_command(command, window, cx),
        }
        cx.notify();
    }

    pub fn run_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::NewNote => self.ask_new_note(None, window, cx),
            Command::GoNotes => self.go_to(Nav::Notes, window, cx),
            Command::GoPlans => self.go_to(Nav::Plans, window, cx),
            Command::Search => self.open_palette(PaletteKind::Search, window, cx),
            Command::TogglePreview => self.toggle_preview(window, cx),
            Command::ToggleSidebar => self.toggle_panel(Panel::Sidebar, window, cx),
            Command::ToggleInspector => self.toggle_panel(Panel::Inspector, window, cx),
            Command::FocusMode => self.toggle_focus_mode(cx),
            Command::ToggleGraph => self.toggle_graph(window, cx),
            Command::Theme => self.cycle_theme(window, cx),
            Command::Mount => self.mount_folder(false, cx),
            Command::MountReadOnly => self.mount_folder(true, cx),
            Command::Settings => self.open_settings(Section::default(), window, cx),
            Command::DailyNote => self.open_daily_note(window, cx),
            Command::Capture => self.open_capture(window, cx),
            Command::Release => self.ask_release(window, cx),
            Command::OpenBoard => self.open_tasks(Some(TaskView::Board), window, cx),
            Command::NewTask => self.new_task(window, cx),
            Command::MyTasks => self.open_tasks(Some(TaskView::Mine), window, cx),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzal_vault::{Root, RootKind};

    #[test]
    fn switcher_ranks_notes_and_filters_commands() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Proyecto Alfa.md", "Beta.md"] {
            std::fs::write(dir.path().join(name), "uno\ndos alfa").unwrap();
        }
        let vault = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
        let index = index_of(&vault);
        assert_eq!(switch(&index, "alf")[0].label, "Proyecto Alfa");
        assert_eq!(switch(&index, "").len(), 2 + COMMANDS.len());
        let only = switch(&index, "> tema");
        assert_eq!(only[0].choice, Choice::Command(Command::Theme));
        assert!(search(&vault, "alfa").iter().any(|h| h.label == "Beta"));
    }

    #[test]
    fn snippets_show_the_matching_line() {
        assert_eq!(snippet("# T\n\nhola Mundo", "mundo"), "hola Mundo");
        assert_eq!(snippet("\nprimera\nb", "zzz"), "primera");
        assert_eq!(snippet("", "a"), "");
    }
}

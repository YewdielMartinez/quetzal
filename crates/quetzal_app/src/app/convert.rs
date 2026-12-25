//! "Convertir en tareas": the preview of what a board's selection would create, the creation and
//! the links written back. The tasks and their rules are `eco_tasks`'.
//!
//! The tasks are created first, all or none; only then do the elements get their links, as one
//! undo step. Whatever keeps the links from the board is said, because the tasks exist.
//!
//! **Recognising a task already created.** An element that links to a task that exists is one. A
//! line of a list, or an element that keeps another link, cannot carry it: they are recognised by
//! a task of the same title that links back to the board. A plain element whose title such a task
//! has (its link was undone) is offered unchecked.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eco_canvas::{Command, ElementId};
use eco_link::LinkUri;
use eco_tasks::{Actor, NewTask, Task, TaskError};
use gpui::{AppContext as _, Context, Entity, Window};
use mk_ui::toast::Toast;
use mk_ui::TextField;

mod read;
mod undo;

use self::read::{dests, known, Read};
pub use self::undo::Conversion;
use super::QuetzalApp;
use crate::canvas::convert::{self, Piece};
use crate::plans::split::MAX_TASKS;
use crate::service;
use crate::tasks::open::{checked_dir, now};

/// Where the tasks can go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dest {
    pub name: String,
    pub project: Option<PathBuf>,
    pub dir: PathBuf,
    /// `(status, title)` of its board's columns.
    pub columns: Vec<(String, String)>,
    /// The link its tasks keep to the whiteboard.
    pub(super) back: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    New,
    /// A task of this board has the title, but nothing ties it to the element.
    Similar,
    /// "Ya es tarea".
    Created,
}

pub struct Row {
    pub piece: Piece,
    pub status: Status,
    task: Option<(String, PathBuf)>,
    free: bool,
    pub checked: bool,
    pub field: Entity<TextField>,
}

impl Row {
    /// It has a link of its own, which stays.
    pub fn keeps_link(&self) -> bool {
        !self.free && self.status != Status::Created
    }
}

/// An arrow: `to` waits for `from`, both rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dependency {
    pub from: usize,
    pub to: usize,
    pub off: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DepState {
    On,
    /// Turned off by the user.
    Off,
    /// One of its two is not going to be created.
    Unchecked,
    /// Part of a loop: never created.
    Cycle,
    /// The blocker is a task of another project.
    Elsewhere,
}

/// The preview on screen.
pub struct Convert {
    board: PathBuf,
    pub title: String,
    pub dests: Vec<Dest>,
    pub dest: usize,
    /// The status the tasks start in.
    pub column: String,
    pub rows: Vec<Row>,
    pub deps: Vec<Dependency>,
    pub busy: bool,
    pub error: Option<String>,
}

impl Convert {
    pub fn chosen(&self) -> usize {
        self.rows.iter().filter(|r| r.checked).count()
    }

    pub fn dest(&self) -> &Dest {
        &self.dests[self.dest]
    }

    pub fn dep_states(&self) -> Vec<DepState> {
        let dir = &self.dest().dir;
        let mut states: Vec<DepState> = self
            .deps
            .iter()
            .map(|d| {
                let (from, to) = (&self.rows[d.from], &self.rows[d.to]);
                let other = from.status == Status::Created
                    && from
                        .task
                        .as_ref()
                        .is_none_or(|t| !crate::settings::same_folder(&t.1, dir));
                if d.off {
                    DepState::Off
                } else if other {
                    DepState::Elsewhere
                } else if !to.checked || (from.status != Status::Created && !from.checked) {
                    DepState::Unchecked
                } else {
                    DepState::On
                }
            })
            .collect();
        let live: Vec<usize> = (0..states.len())
            .filter(|&i| states[i] == DepState::On)
            .collect();
        let edges: Vec<(usize, usize)> = live
            .iter()
            .map(|&i| (self.deps[i].from, self.deps[i].to))
            .collect();
        for (i, looped) in live.into_iter().zip(convert::in_cycle(&edges)) {
            if looped {
                states[i] = DepState::Cycle;
            }
        }
        states
    }

    fn default_column(dest: &Dest, wanted: &str) -> String {
        let has = |id: &str| dest.columns.iter().any(|c| c.0 == id);
        let found = [wanted, "todo"].into_iter().find(|id| has(id));
        found.map_or_else(
            || {
                dest.columns
                    .first()
                    .map_or_else(|| "todo".to_string(), |c| c.0.clone())
            },
            str::to_owned,
        )
    }
}

impl QuetzalApp {
    /// Opens the preview of the board's selection. Nothing is written but the board itself.
    pub fn open_convert(&mut self, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let view = self.canvas.view.read(cx);
        let Some(path) = view.path().map(Path::to_path_buf) else {
            return;
        };
        let pieces = view.pieces();
        if pieces.is_empty() {
            self.toast(
                Toast::info("No hay figuras ni textos con palabras que convertir"),
                cx,
            );
            return;
        }
        let arrows = view
            .editor()
            .map_or_else(Vec::new, |e| convert::arrows(e.scene()));
        self.canvas.view.update(cx, |view, cx| view.save_now(cx));
        let (shared, vault_dir) = (service.shared(), self.vault_dir.clone());
        let board = path.clone();
        let work = cx.background_spawn(async move {
            let vault = service::read(&shared);
            let (dests, dest) = dests(&vault, &vault_dir, &board);
            let known = known(&vault, &board, &pieces);
            (pieces, Read { dests, dest, known })
        });
        self.canvas.convert_task = Some(cx.spawn(async move |this, cx| {
            let (pieces, read) = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.show_convert(path, pieces, arrows, read, cx)
            });
        }));
    }

    fn show_convert(
        &mut self,
        board: PathBuf,
        pieces: Vec<Piece>,
        arrows: Vec<(ElementId, ElementId)>,
        read: Read,
        cx: &mut Context<Self>,
    ) {
        if self.canvas.view.read(cx).path() != Some(board.as_path()) {
            return;
        }
        let mut left = MAX_TASKS;
        let rows: Vec<Row> = pieces
            .into_iter()
            .zip(read.known)
            .map(|(piece, known)| {
                let checked = known.status == Status::New && !piece.done && left > 0;
                left -= usize::from(checked);
                let field = self.new_field("Título de la tarea", cx);
                field.update(cx, |f, cx| f.set_text(&piece.title, cx));
                Row {
                    piece,
                    status: known.status,
                    task: known.task,
                    free: known.free,
                    checked,
                    field,
                }
            })
            .collect();
        let of = |id: &ElementId| {
            let rows = &rows;
            (0..rows.len())
                .filter(|&i| &rows[i].piece.element == id)
                .collect::<Vec<_>>()
        };
        let mut deps = Vec::new();
        for (before, after) in &arrows {
            for from in of(before) {
                // A task that exists is not changed.
                for to in of(after) {
                    if rows[to].status != Status::Created {
                        deps.push(Dependency {
                            from,
                            to,
                            off: false,
                        });
                    }
                }
            }
        }
        let column = Convert::default_column(&read.dests[read.dest], "todo");
        self.canvas.convert = Some(Convert {
            title: crate::canvas::store::name_of(&board),
            board,
            dests: read.dests,
            dest: read.dest,
            column,
            rows,
            deps,
            busy: false,
            error: None,
        });
        cx.notify();
    }

    pub fn close_convert(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.canvas.convert.take().is_some();
        if open {
            self.tasks.menu = None;
            self.focus_editor(window, cx);
            cx.notify();
        }
        open
    }

    /// Changes something of the preview.
    fn with_convert(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Convert)) {
        if let Some(convert) = self.canvas.convert.as_mut().filter(|c| !c.busy) {
            convert.error = None;
            f(convert);
            cx.notify();
        }
    }

    pub fn check_convert(&mut self, index: usize, checked: bool, cx: &mut Context<Self>) {
        self.with_convert(cx, |convert| {
            let full = checked && convert.chosen() >= MAX_TASKS;
            if let Some(row) = convert.rows.get_mut(index) {
                row.checked = checked && !full && row.status != Status::Created;
            }
            convert.error =
                full.then(|| format!("Se crean como máximo {MAX_TASKS} tareas de una vez"));
        });
    }

    pub fn toggle_dependency(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        self.with_convert(cx, |convert| {
            if let Some(dep) = convert.deps.get_mut(index) {
                dep.off = !on;
            }
        });
    }

    pub fn convert_to(&mut self, dest: usize, cx: &mut Context<Self>) {
        self.with_convert(cx, |convert| {
            if let Some(found) = convert.dests.get(dest) {
                convert.column = Convert::default_column(found, &convert.column);
                convert.dest = dest;
            }
        });
    }

    pub fn convert_column(&mut self, column: String, cx: &mut Context<Self>) {
        self.with_convert(cx, |convert| convert.column = column);
    }

    fn convert_failed(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(convert) = &mut self.canvas.convert {
            convert.busy = false;
            convert.error = Some(message);
        } else {
            self.notify_user(message, cx);
        }
        cx.notify();
    }

    /// Creates the checked tasks, all or none, then ties their elements to them.
    pub fn confirm_convert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.canvas.view.read(cx);
        let conflict = view.in_conflict();
        let Some(convert) = self.canvas.convert.as_mut().filter(|c| !c.busy) else {
            return;
        };
        if conflict {
            let message = "La pizarra cambió en disco: elige primero qué versión conservar. No \
                           se creó ninguna tarea.";
            return self.convert_failed(message.into(), cx);
        }
        let states = convert.dep_states();
        let title = |index: usize| convert.rows[index].field.read(cx).text().trim().to_string();
        let dest = convert.dest().clone();
        let mut new = Vec::new();
        // The element of each task, its link now and whether the task's may replace it.
        let mut owners = Vec::new();
        for (index, row) in convert.rows.iter().enumerate() {
            if !row.checked {
                continue;
            }
            let blocked_by = convert
                .deps
                .iter()
                .zip(&states)
                .filter(|(d, s)| d.to == index && **s == DepState::On)
                .map(|(d, _)| match &convert.rows[d.from].task {
                    Some(task) => task.0.clone(),
                    None => title(d.from),
                })
                .collect();
            new.push(NewTask {
                title: title(index),
                status: Some(convert.column.clone()),
                body: row.piece.body.clone(),
                blocked_by,
                links: dest.back.iter().cloned().collect(),
                ..NewTask::default()
            });
            owners.push((row.piece.element.clone(), row.piece.link.clone(), row.free));
        }
        if new.is_empty() {
            return;
        }
        if new.iter().any(|t| t.title.is_empty()) {
            return self.convert_failed("Hay una tarea sin título".into(), cx);
        }
        convert.busy = true;
        convert.error = None;
        let board = convert.board.clone();
        let vault_dir = self.vault_dir.clone();
        let done = self.tasks.writers.run(&dest.dir, move |store| {
            checked_dir(&vault_dir, dest.project.as_deref()).map_err(TaskError::Invalid)?;
            if let Some(project) = &dest.project {
                quetzal_mcp::ensure_project_id(project, &dest.name);
            }
            let written = store.create(new, &Actor::User, &now())?;
            // Read here, before anything else writes to the folder.
            let made = Conversion::of(vault_dir, dest.project, &written);
            Ok::<_, TaskError>((written, made))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = done.await;
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(Ok((written, made))) => {
                    app.converted(&board, owners, &written, made, window, cx);
                }
                Ok(Err(e)) => {
                    let message = format!("{e}. No se creó ninguna tarea.");
                    app.convert_failed(message, cx);
                }
                Err(_) => app.convert_failed("No se pudo guardar".into(), cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn converted(
        &mut self,
        board: &Path,
        owners: Vec<(ElementId, Option<String>, bool)>,
        written: &[Task],
        made: Conversion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_convert(window, cx);
        self.take_written(written);
        self.index_written(written.iter().map(|t| t.path.clone()).collect(), cx);
        let count = match written.len() {
            1 => "1 tarea creada".to_string(),
            n => format!("{n} tareas creadas"),
        };
        let view = self.canvas.view.read(cx);
        let scene = view
            .editor()
            .filter(|_| view.path() == Some(board))
            .map(|e| e.scene());
        let Some(scene) = scene else {
            self.notify_user(
                format!("{count}, pero la pizarra ya no está abierta: no quedaron ligadas."),
                cx,
            );
            return;
        };
        let mut commands = Vec::new();
        let mut seen = Vec::new();
        let mut lost = 0;
        for ((element, link, free), task) in owners.into_iter().zip(written) {
            if !free || seen.contains(&element) {
                continue;
            }
            seen.push(element.clone());
            match scene.get(&element) {
                Some(found) if found.link == link => commands.push(Command::SetLink {
                    id: element,
                    link: Some(
                        LinkUri::QuetzalTask {
                            id: task.id.to_string(),
                        }
                        .to_string(),
                    ),
                }),
                _ => lost += 1,
            }
        }
        let linked = !commands.is_empty();
        let applied = !linked
            || self
                .canvas
                .view
                .update(cx, |view, cx| view.link_tasks(commands, Arc::new(made), cx));
        if !applied {
            self.notify_user(
                format!("{count}, pero la pizarra no se puede cambiar: no quedaron ligadas."),
                cx,
            );
        } else if linked && self.canvas.view.read(cx).in_conflict() {
            self.notify_user(
                format!(
                    "{count}. La pizarra cambió en disco: sus enlaces solo se guardan si \
                     conservas tus cambios."
                ),
                cx,
            );
        } else if lost > 0 {
            self.notify_user(
                format!(
                    "{count}, pero la pizarra cambió: {lost} sin enlace. Las tareas ya existen."
                ),
                cx,
            );
        } else if linked {
            self.toast(
                Toast::success(format!("{count}. Deshacer también las quita.")),
                cx,
            );
        } else {
            self.toast(Toast::success(count), cx);
        }
    }
}

//! Board settings. The board file is only written when the user customises the board.

use std::path::{Path, PathBuf};

use eco_tasks::{Actor, Board, BoardView, CardField, Column, GroupBy, OnFinish, Tone};
use gpui::{Context, Entity, Window};
use mk_ui::toast::Toast;
use mk_ui::TextField;

use super::load::BoardFile;
use super::model::{self, PERSONAL};
use super::open::checked_dir;
use crate::app::QuetzalApp;

pub struct ColumnForm {
    pub id: String,
    pub field: Entity<TextField>,
}

pub struct BoardForm {
    scope: String,
    /// The file the board came from.
    path: Option<PathBuf>,
    board: Board,
    pub title: Entity<TextField>,
    pub columns: Vec<ColumnForm>,
    pub new_column: Entity<TextField>,
    pub done: bool,
    /// How the board looks, as the form has it.
    pub view: BoardView,
    pub saving: bool,
}

impl BoardForm {
    pub fn implicit(&self) -> bool {
        self.path.is_none()
    }

    /// The board as the form has it.
    fn board(&self, cx: &gpui::App) -> Board {
        let text = |f: &Entity<TextField>| f.read(cx).text().trim().to_string();
        let mut board = self.board.clone();
        board.title = text(&self.title);
        board.columns = self
            .columns
            .iter()
            .map(|c| {
                let title = text(&c.field);
                Column {
                    id: c.id.clone(),
                    title: if title.is_empty() {
                        c.id.clone()
                    } else {
                        title
                    },
                }
            })
            .collect();
        board.view = self.view.clone();
        board
            .view
            .colors
            .retain(|id, _| board.columns.iter().any(|c| &c.id == id));
        board.on_finish = if self.done {
            OnFinish::Done
        } else {
            OnFinish::Review
        };
        board
    }
}

/// A file for a new board, never a note already there.
fn free_name(dir: &Path) -> PathBuf {
    (1..)
        .map(|n| match n {
            1 => dir.join("Tablero.md"),
            n => dir.join(format!("Tablero {n}.md")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join("Tablero.md"))
}

impl QuetzalApp {
    /// The board on screen, its file if it has one, and for a new one what its file should say.
    fn board_to_save(&self) -> (Option<PathBuf>, Board) {
        let scope = &self.tasks.scope;
        let file = match &self.tasks.board_file {
            Some(path) => self.tasks.data.boards.iter().find(|b| &b.path == path),
            None => self.tasks.data.board_of(scope),
        };
        let path = file.map(|f| f.path.clone());
        let mut board = self.tasks.board();
        if path.is_none() {
            board.title = self
                .tasks
                .data
                .scope(scope)
                .map_or_else(String::new, |s| s.name.clone());
            // Otherwise a board of the vault would rule over every project too.
            if scope == PERSONAL {
                board.filter.project = Some(PERSONAL.into());
            }
        }
        (path, board)
    }

    pub fn open_board_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tasks.loaded {
            return;
        }
        let scope = self.tasks.scope.clone();
        let (path, board) = self.board_to_save();
        let done = match &path {
            Some(_) => board.on_finish == OnFinish::Done,
            None => self.settings.tasks.new_board_done,
        };
        let title = self.new_field("Nombre del tablero", cx);
        title.update(cx, |f, cx| f.set_text(&board.title, cx));
        let columns = board
            .columns
            .iter()
            .map(|c| {
                let field = self.new_field("Nombre de la columna", cx);
                field.update(cx, |f, cx| f.set_text(&c.title, cx));
                ColumnForm {
                    id: c.id.clone(),
                    field,
                }
            })
            .collect();
        let new_column = self.new_field("Nueva columna", cx);
        cx.subscribe(&new_column, |app, _, event, cx| {
            if matches!(event, mk_ui::TextFieldEvent::Submit) {
                app.add_column(cx);
            }
        })
        .detach();
        window.focus(&self.focus);
        self.tasks.menu = None;
        let view = board.view.clone();
        self.tasks.form = Some(BoardForm {
            view,
            scope,
            path,
            board,
            title,
            columns,
            new_column,
            done,
            saving: false,
        });
        cx.notify();
    }

    pub fn close_board_settings(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.tasks.form.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    pub fn add_column(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.tasks.form else {
            return;
        };
        let title = form.new_column.read(cx).text().trim().to_string();
        if title.is_empty() {
            return;
        }
        let taken: Vec<String> = form.columns.iter().map(|c| c.id.clone()).collect();
        let field = self.new_field("Nombre de la columna", cx);
        field.update(cx, |f, cx| f.set_text(&title, cx));
        let Some(form) = &mut self.tasks.form else {
            return;
        };
        // A default column that comes back keeps its meaning.
        let known = Board::default()
            .columns
            .into_iter()
            .find(|c| c.title.eq_ignore_ascii_case(&title))
            .filter(|c| !taken.contains(&c.id));
        form.columns.push(ColumnForm {
            id: known.map_or_else(|| model::column_id(&title, &taken), |c| c.id),
            field,
        });
        form.new_column.update(cx, |f, cx| f.set_text("", cx));
        cx.notify();
    }

    pub fn move_column(&mut self, index: usize, up: bool, cx: &mut Context<Self>) {
        let Some(form) = &mut self.tasks.form else {
            return;
        };
        let other = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1).filter(|&i| i < form.columns.len())
        };
        if let Some(other) = other.filter(|_| index < form.columns.len()) {
            form.columns.swap(index, other);
            cx.notify();
        }
    }

    /// Its tasks keep their status and show under "Otras".
    pub fn remove_column(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(form) = &mut self.tasks.form else {
            return;
        };
        if form.columns.len() > 1 && index < form.columns.len() {
            form.columns.remove(index);
            cx.notify();
        }
    }

    pub fn set_board_done(&mut self, done: bool, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.tasks.form {
            form.done = done;
            cx.notify();
        }
    }

    /// A change of the form's looks.
    pub fn edit_board_view(&mut self, change: impl FnOnce(&mut BoardView), cx: &mut Context<Self>) {
        if let Some(form) = &mut self.tasks.form {
            change(&mut form.view);
            self.tasks.menu = None;
            cx.notify();
        }
    }

    pub fn set_column_tone(&mut self, id: String, tone: Option<Tone>, cx: &mut Context<Self>) {
        self.edit_board_view(
            |view| match tone {
                Some(tone) => {
                    view.colors.insert(id, tone);
                }
                None => {
                    view.colors.remove(&id);
                }
            },
            cx,
        );
    }

    pub fn toggle_card_field(&mut self, field: CardField, cx: &mut Context<Self>) {
        self.edit_board_view(
            |view| {
                if !view.hidden.remove(&field) {
                    view.hidden.insert(field);
                }
            },
            cx,
        );
    }

    /// Adds the tag as the last column, or takes it out.
    pub fn toggle_tag_column(&mut self, tag: &str, cx: &mut Context<Self>) {
        self.edit_board_view(
            |view| {
                let before = view.tag_columns.len();
                view.tag_columns.retain(|t| !t.eq_ignore_ascii_case(tag));
                if view.tag_columns.len() == before {
                    view.tag_columns.push(tag.into());
                }
            },
            cx,
        );
    }

    /// Factory looks, columns and agent rule; the name, the filter and the tasks stay. Takes
    /// effect on "Guardar".
    pub fn reset_board_form(&mut self, cx: &mut Context<Self>) {
        if self.tasks.form.is_none() {
            return;
        }
        let columns: Vec<ColumnForm> = Board::default()
            .columns
            .iter()
            .map(|c| {
                let field = self.new_field("Nombre de la columna", cx);
                field.update(cx, |f, cx| f.set_text(&c.title, cx));
                ColumnForm {
                    id: c.id.clone(),
                    field,
                }
            })
            .collect();
        if let Some(form) = &mut self.tasks.form {
            form.columns = columns;
            form.view = BoardView::default();
            form.done = false;
            cx.notify();
        }
    }

    /// "Agrupar por" from the header: shown at once and saved in the board's file.
    pub fn set_group_by(&mut self, group_by: GroupBy, cx: &mut Context<Self>) {
        self.tasks.menu = None;
        if !self.tasks.loaded || self.tasks.board().view.group_by == group_by {
            cx.notify();
            return;
        }
        let (path, mut board) = self.board_to_save();
        board.view.group_by = group_by;
        let scope = self.tasks.scope.clone();
        self.tasks.board_draft = Some((scope.clone(), board.clone()));
        self.tasks.quick = None;
        self.relayout(cx);
        self.write_board(scope, path, board, cx);
    }

    pub fn save_board_settings(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.tasks.form.as_mut().filter(|f| !f.saving) else {
            return;
        };
        form.saving = true;
        let Some(form) = &self.tasks.form else {
            return;
        };
        let board = form.board(cx);
        let (scope, path) = (form.scope.clone(), form.path.clone());
        self.write_board(scope, path, board, cx);
    }

    fn write_board(
        &mut self,
        scope: String,
        path: Option<PathBuf>,
        board: Board,
        cx: &mut Context<Self>,
    ) {
        let Some(scope) = self.tasks.data.scope(&scope).cloned() else {
            return;
        };
        let vault = self.vault_dir.clone();
        let done = self.tasks.writers.run(&scope.dir, move |_| {
            let path = match path {
                Some(path) => path,
                None => {
                    let dir = checked_dir(&vault, scope.project.as_deref())?;
                    if let Some(project) = &scope.project {
                        quetzal_mcp::ensure_project_id(project, &scope.name);
                    }
                    // A change just before may have created it.
                    let own = dir.join("Tablero.md");
                    if Board::read(&own).is_ok() {
                        own
                    } else {
                        free_name(&dir)
                    }
                }
            };
            board
                .save(&path, &Actor::User)
                .map(|()| (path, board))
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(Ok((path, board))) => app.board_written(path, board, cx),
                result => {
                    let error = match result {
                        Ok(Err(e)) => e,
                        _ => "el hilo de escritura terminó".into(),
                    };
                    if let Some(form) = &mut app.tasks.form {
                        form.saving = false;
                    }
                    app.tasks.board_draft = None;
                    app.relayout(cx);
                    app.toast(
                        Toast::error(format!("No se pudo guardar el tablero: {error}")),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Puts the saved board in the data, ahead of the index.
    fn board_written(&mut self, path: PathBuf, board: Board, cx: &mut Context<Self>) {
        let was_form = self.tasks.form.as_ref().is_some_and(|f| f.saving);
        let scope = match (&self.tasks.form, &self.tasks.board_draft) {
            (Some(form), _) if was_form => form.scope.clone(),
            (_, Some(draft)) => draft.0.clone(),
            _ => self.tasks.scope.clone(),
        };
        if was_form {
            self.tasks.form = None;
        }
        if self.tasks.board_file.is_some() {
            self.tasks.board_file = Some(path.clone());
        }
        match self.tasks.data.boards.iter_mut().find(|b| b.path == path) {
            Some(file) => file.board = board.clone(),
            None => self.tasks.data.boards.push(BoardFile {
                scope,
                path: path.clone(),
                board: board.clone(),
            }),
        }
        // A newer change may still be on its way.
        if self
            .tasks
            .board_draft
            .as_ref()
            .is_some_and(|d| d.1.view == board.view)
        {
            self.tasks.board_draft = None;
        }
        // An older load would show the board as it was; the index update loads again.
        self.tasks.load_task = None;
        self.index_written(vec![path], cx);
        self.relayout(cx);
    }
}

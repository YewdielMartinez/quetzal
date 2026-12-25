//! The writing helps in the running editor: keys, typed characters, clicks, the `/` menu,
//! templates and tables. Every change is one `apply_edit`, that is, one undo step.

use eco_notes::{
    add_table_column, add_table_row, auto_pair, commands_matching, indent_list, realign_table,
    remove_pair, remove_table_column, remove_table_row, toggle_task_at, wrap_url_paste, Command,
    Edit,
};
use gpui::{
    App, Context, Entity, EntityId, Focusable as _, Keystroke, MouseButton, MouseDownEvent, Pixels,
    Point, ScrollHandle, WeakEntity, Window,
};
use mk_ui::selectable::SelectionGroup;
use mk_ui::{TextField, TypedEdit};
use quetzal_vault::{NoteId, RootKind};
use std::ops::Range;
use std::sync::Arc;

use super::demo::Demo;
use super::prefs::today;
use super::QuetzalApp;
use crate::complete::{Candidate, Trigger, TEMPLATE_QUERY};
use crate::format_ops::{self, Format};
use crate::markdown::{self, Block};
use crate::templates::{self, Template};

const HELP: &str = include_str!("../../../../assets/help/markdown.md");

/// The `/` menu, in order: the command and how it looks written. `None` is the templates.
const SLASH: [(Option<Command>, &str); 13] = [
    (Some(Command::Heading1), "# "),
    (Some(Command::Heading2), "## "),
    (Some(Command::Heading3), "### "),
    (Some(Command::Task), "- [ ]"),
    (Some(Command::Bullet), "- "),
    (Some(Command::Table), "| a | b |"),
    (Some(Command::Code), "```"),
    (Some(Command::Quote), "> "),
    (Some(Command::Today), "año-mes-día"),
    (None, "Reunión, Plan…"),
    (Some(Command::Separator), "---"),
    (Some(Command::Link), "[texto](url)"),
    (Some(Command::NoteLink), "[[nota]]"),
];
const TEMPLATE_LABEL: &str = "Plantilla";

/// Where the floating controls were placed: what they hang from and its painted position.
pub type Placed = (Range<usize>, usize, Point<Pixels>, Point<Pixels>);

pub struct Typing {
    selection: Option<(EntityId, Range<usize>)>,
    /// The table being edited, to align it when the caret leaves.
    table: Option<(EntityId, usize)>,
    /// The mouse is down on the editor: the floating controls wait.
    pub pressed: bool,
    pub placed: Option<Placed>,
    /// A dialog with a name field has just opened: it takes the focus from it.
    pub focus_dialog: bool,
    /// The help sheet, parsed when first opened.
    pub help: Option<Arc<Vec<Block>>>,
    pub help_selection: SelectionGroup,
    pub help_scroll: ScrollHandle,
    pub demo: Demo,
}

impl Typing {
    pub fn new(cx: &mut Context<QuetzalApp>) -> Self {
        Self {
            selection: None,
            table: None,
            pressed: false,
            placed: None,
            focus_dialog: false,
            help: None,
            help_selection: SelectionGroup::new(cx),
            help_scroll: ScrollHandle::new(),
            demo: Demo::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    AddRow,
    AddColumn,
    RemoveRow,
    RemoveColumn,
}

fn typed(edit: Edit) -> TypedEdit {
    TypedEdit {
        range: edit.range,
        text: edit.text,
        selection: edit.selection,
    }
}

/// Applies an edit of `eco_notes` as one undo step; one that changes no text only moves.
fn apply(editor: &Entity<TextField>, edit: Edit, cx: &mut App) {
    editor.update(cx, |field, cx| {
        if edit.is_noop() {
            field.set_selection(edit.selection, cx);
        } else {
            field.apply_edit(typed(edit), cx);
        }
    });
}

/// What typing `text_typed` does besides inserting it. Runs inside the field's update.
pub(crate) fn typed_hook(
    app: &WeakEntity<QuetzalApp>,
    text: &str,
    selection: Range<usize>,
    text_typed: &str,
    cx: &App,
) -> Option<TypedEdit> {
    if !app.upgrade()?.read(cx).settings.editor.helps.auto_close {
        return None;
    }
    let mut chars = text_typed.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    auto_pair(text, selection, c).map(typed)
}

pub(super) fn slash_items() -> Vec<Candidate> {
    SLASH
        .iter()
        .enumerate()
        .map(|(index, (command, hint))| Candidate {
            label: command.map_or(TEMPLATE_LABEL, Command::label).to_string(),
            detail: (*hint).to_string(),
            keys: String::new(),
            insert: index.to_string(),
            board: false,
        })
        .collect()
}

pub(super) fn slash_hits(items: &[Candidate], query: &str) -> Vec<(usize, Vec<usize>)> {
    let found = commands_matching(query);
    let template = TEMPLATE_QUERY.starts_with(&query.to_lowercase());
    items
        .iter()
        .enumerate()
        .zip(SLASH)
        .filter(|(_, (command, _))| command.map_or(template, |c| found.contains(&c)))
        .map(|((index, _), _)| (index, Vec::new()))
        .collect()
}

fn iso_today() -> String {
    let (year, month, day) = today();
    format!("{year:04}-{month:02}-{day:02}")
}

impl QuetzalApp {
    /// The editor of the active note, when it can be written to.
    pub(crate) fn writable_editor(&self) -> Option<Entity<TextField>> {
        if self.tasks.open {
            return self.tasks.editor();
        }
        self.tabs
            .active()
            .filter(|t| !t.read_only)
            .map(|t| t.editor.clone())
    }

    /// Keys of the helps; `true` keeps the key from the editor and from the app shortcuts.
    pub(crate) fn typing_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(editor) = self.writable_editor() else {
            return false;
        };
        let m = key.modifiers;
        if !editor.focus_handle(cx).is_focused(window) || m.platform || m.function {
            return false;
        }
        let helps = self.settings.editor.helps;
        let field = editor.read(cx);
        let (text, selection) = (field.text(), field.selection());
        let caret = field.caret();
        let empty = selection.is_empty();
        let plain = !m.control && !m.alt;
        let ctrl = m.control && !m.alt && !m.shift;
        if format_ops::is_list_shortcut(&key.key, m.control, m.shift, m.alt) {
            self.format_selection(Format::List, cx);
            return true;
        }
        let edit = match key.key.as_str() {
            "enter" if plain && !m.shift && empty && helps.continue_lists => {
                format_ops::enter_edit(text, caret)
            }
            "tab" if plain => {
                if let Some(edit) = format_ops::tab_in_table(text, caret, m.shift) {
                    Some(edit)
                } else {
                    let indented = indent_list(text, selection.clone(), m.shift);
                    // A list line keeps the focus even when it cannot go further out.
                    if indented.is_none() && indent_list(text, selection, false).is_some() {
                        return true;
                    }
                    indented
                }
            }
            "backspace" if plain && !m.shift && empty && helps.auto_close => {
                remove_pair(text, caret)
            }
            "v" if ctrl && !empty && helps.paste_url => cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .and_then(|pasted| wrap_url_paste(text, selection, &pasted)),
            "i" if ctrl => {
                self.format_selection(Format::Italic, cx);
                return true;
            }
            // Without a selection these two stay the app's.
            "b" if ctrl && !empty => {
                self.format_selection(Format::Bold, cx);
                return true;
            }
            "k" if ctrl && !empty => {
                self.format_selection(Format::Link, cx);
                return true;
            }
            _ => None,
        };
        let Some(edit) = edit else {
            return false;
        };
        apply(&editor, edit, cx);
        true
    }

    pub fn format_selection(&mut self, format: Format, cx: &mut Context<Self>) {
        let Some(editor) = self.writable_editor() else {
            return;
        };
        let field = editor.read(cx);
        if let Some(edit) = format_ops::toggle(field.text(), field.selection(), format) {
            apply(&editor, edit, cx);
        }
    }

    /// A press on the editor, after the field has put the caret there: checkboxes, and links
    /// with Ctrl.
    pub fn editor_pressed(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.typing.pressed = true;
        cx.notify();
        let Some(editor) = self.active_editor(cx) else {
            return;
        };
        let read_only = !self.tasks.open && self.tabs.active().is_some_and(|t| t.read_only);
        let field = editor.read(cx);
        if event.button != MouseButton::Left || !field.selection().is_empty() {
            return;
        }
        let (text, caret) = (field.text(), field.caret());
        // The click is on the bytes `range`, not past the end of their line.
        let on = |range: &Range<usize>| {
            let (Some(from), Some(to)) = (
                field.offset_bounds(range.start),
                field.offset_bounds(range.end),
            ) else {
                return false;
            };
            let at = event.position;
            let one_line = from.top() == to.top();
            at.y >= from.top()
                && at.y <= to.bottom()
                && (!one_line || (at.x >= from.left() && at.x <= to.right()))
        };
        if event.modifiers.control {
            let link = format_ops::link_at(text, caret).filter(|(range, _)| on(range));
            if let Some((_, link)) = link {
                self.follow_link(&link.url(), window, cx);
            }
            return;
        }
        if read_only || event.click_count != 1 || event.modifiers.shift {
            return;
        }
        if format_ops::checkbox_at(text, caret).is_some_and(|range| on(&range)) {
            if let Some(mut edit) = toggle_task_at(text, caret) {
                edit.selection = caret..caret;
                apply(&editor, edit, cx);
            }
        }
    }

    pub fn editor_released(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.typing.pressed) {
            cx.notify();
        }
    }

    pub fn table_action(&mut self, action: TableAction, cx: &mut Context<Self>) {
        let Some(editor) = self.writable_editor() else {
            return;
        };
        let field = editor.read(cx);
        let op = match action {
            TableAction::AddRow => add_table_row,
            TableAction::AddColumn => add_table_column,
            TableAction::RemoveRow => remove_table_row,
            TableAction::RemoveColumn => remove_table_column,
        };
        let edit = op(field.text(), field.caret());
        if let Some(edit) = edit {
            apply(&editor, edit, cx);
        }
    }

    /// After an edit: remembers the table it happened in.
    pub(crate) fn edited_table(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let field = editor.read(cx);
        if let Some(table) = format_ops::table_at(field.text(), field.caret()) {
            self.typing.table = Some((editor.entity_id(), table.start));
        }
    }

    /// The editor moved its caret or selection (or was repainted for another reason).
    pub(crate) fn selection_changed(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let field = editor.read(cx);
        let (selection, caret) = (field.selection(), field.caret());
        let floating = !selection.is_empty() || format_ops::table_at(field.text(), caret).is_some();
        let now = Some((editor.entity_id(), selection.clone()));
        if self.typing.selection != now || floating {
            self.typing.selection = now;
            cx.notify();
        }
        let Some((id, start)) = self.typing.table else {
            return;
        };
        if id != editor.entity_id() || !selection.is_empty() {
            return;
        }
        let text = editor.read(cx).text();
        if format_ops::table_at(text, caret).is_some_and(|t| t.start == start) {
            return;
        }
        self.typing.table = None;
        let Some(table) = text
            .is_char_boundary(start.min(text.len()))
            .then(|| format_ops::table_at(text, start.min(text.len())))
            .flatten()
        else {
            return;
        };
        let block = &text[table.clone()];
        let aligned = realign_table(block);
        if aligned == block {
            return;
        }
        let caret = if caret > table.end {
            (caret + aligned.len()).saturating_sub(block.len())
        } else {
            caret.min(table.start + aligned.len())
        };
        apply(editor, Edit::new(table, aligned, caret..caret), cx);
    }

    pub(super) fn run_slash(
        &mut self,
        editor: &Entity<TextField>,
        trigger: &Trigger,
        item: &str,
        cx: &mut Context<Self>,
    ) {
        let Some((command, _)) = item.parse::<usize>().ok().and_then(|i| SLASH.get(i)) else {
            return;
        };
        let field = editor.read(cx);
        let (text, caret) = (field.text(), field.caret());
        let edit = match command {
            Some(command) => {
                format_ops::slash_edit(text, trigger.start, caret, *command, &iso_today())
            }
            None => {
                // The popup opens again with the templates.
                let to = trigger.from + TEMPLATE_QUERY.len();
                Some(Edit::new(trigger.from..caret, TEMPLATE_QUERY, to..to))
            }
        };
        if let Some(edit) = edit {
            apply(editor, edit, cx);
        }
    }

    pub(super) fn template_items(&self) -> Vec<Candidate> {
        templates::all(&self.vault_dir)
            .into_iter()
            .map(|t| Candidate {
                label: t.name.clone(),
                detail: String::new(),
                keys: String::new(),
                insert: t.name,
                board: false,
            })
            .collect()
    }

    /// The project of a note in `root`, for `{{proyecto}}`.
    fn project_of(&self, root: usize, id: Option<&NoteId>) -> String {
        let Some(service) = &self.service else {
            return String::new();
        };
        let vault = service.read();
        if let Some(project) = id
            .and_then(|id| vault.get(id))
            .and_then(|n| n.project.clone())
        {
            return project;
        }
        match vault.roots().get(root).map(|r| &r.kind) {
            Some(RootKind::SelachiProject { name }) => name.clone(),
            _ => String::new(),
        }
    }

    /// Writes the template where its `/` query is. Into an empty note it brings its front
    /// matter; a note with text only takes the body.
    pub(super) fn insert_template(
        &mut self,
        editor: &Entity<TextField>,
        trigger: &Trigger,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(template) = templates::all(&self.vault_dir)
            .into_iter()
            .find(|t| t.name == name)
        else {
            return;
        };
        let index = self.tabs.items().iter().position(|t| &t.editor == editor);
        let (title, project) = match index.map(|i| &self.tabs.items()[i]) {
            Some(tab) => (tab.title.clone(), self.project_of(tab.root, Some(&tab.id))),
            // A task's description takes the text, under the task's name.
            None => match &self.tasks.detail {
                Some(detail) if &detail.editor == editor => {
                    (detail.task.title.clone(), String::new())
                }
                _ => return,
            },
        };
        let filled = templates::fill(&template.source, &iso_today(), &title, &project);
        let field = editor.read(cx);
        let (text, caret) = (field.text(), field.caret());
        let (before, after) = (&text[..trigger.start], &text[caret..]);
        let blank = before.trim().is_empty() && after.trim().is_empty();
        let mut body = filled.body.trim_end().to_string();
        let mid_line = !before.rsplit('\n').next().unwrap_or("").trim().is_empty();
        if mid_line {
            body.insert_str(0, "\n\n");
        }
        if !after.starts_with('\n') {
            body.push('\n');
        }
        let to = trigger.start + body.len();
        apply(editor, Edit::new(trigger.start..caret, body, to..to), cx);
        // Repo documents take the text of a template, never its front matter.
        let Some(index) = index else {
            return;
        };
        let repo = self
            .service
            .as_ref()
            .zip(self.tabs.items().get(index))
            .is_some_and(|(s, tab)| s.read().is_repo_document(&tab.id));
        if let Some(front) = filled.front.filter(|_| blank && !repo) {
            self.add_front_matter(index, front, cx);
        }
    }

    /// The template's fields go where front matter lives, not into the text being edited.
    fn add_front_matter(&mut self, index: usize, front: String, cx: &mut Context<Self>) {
        // The body first: the block goes on top of what is on disk.
        self.save_tab(index, cx);
        let (Some(service), Some(tab)) = (self.service.clone(), self.tabs.items().get(index))
        else {
            return;
        };
        let id = tab.id.clone();
        let done = service.submit(move |vault| {
            vault
                .add_front_matter(&id, &front)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| match result {
                Ok(()) => app.after_write(cx),
                Err(e) => app.notify_user(format!("No se pudo completar la plantilla: {e}"), cx),
            });
        })
        .detach();
    }

    pub(super) fn create_from_template(
        &mut self,
        root: usize,
        rel: String,
        template: &Template,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let title = rel.rsplit('/').next().unwrap_or(&rel);
        let title = title.strip_suffix(".md").unwrap_or(title);
        let project = self.project_of(root, None);
        let filled = templates::fill(&template.source, &iso_today(), title, &project);
        let done = service.submit(move |vault| {
            let id = vault
                .create_note(root, &rel, "", &[], &filled.body)
                .map_err(|e| e.to_string())?;
            let front = filled.front.as_ref();
            if let Some(front) = front.filter(|_| !vault.is_repo_document(&id)) {
                vault
                    .add_front_matter(&id, front)
                    .map_err(|e| e.to_string())?;
            }
            Ok(id)
        });
        if self.view == crate::settings::View::Preview {
            self.view = crate::settings::View::Edit;
        }
        self.open_when_done(done, window, cx);
    }

    pub fn open_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typing.help = Some(Arc::new(markdown::parse(HELP)));
        self.typing.help_scroll.set_offset(Point::default());
        self.close_completion(cx);
        // So that Esc reaches the window.
        window.focus(&self.focus);
        cx.notify();
    }

    /// `true` when there was a sheet to close.
    pub fn close_help(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.typing.help.take().is_some();
        if open {
            self.focus_editor(window, cx);
            cx.notify();
        }
        open
    }
}

#[cfg(test)]
#[path = "typing_tests.rs"]
mod tests;

//! "Convertir en tarea": a loose checkbox line of a note becomes a task file and a link to it.

use std::ops::Range;

use eco_tasks::{Actor, NewTask, TaskError};
use gpui::{Context, Entity};
use mk_ui::toast::Toast;
use mk_ui::{TextField, TypedEdit};

use super::open::{checked_dir, now};
use crate::app::QuetzalApp;

/// A title longer than this is kept whole in the description.
const TITLE_CHARS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkbox {
    /// The line, without its line break.
    pub range: Range<usize>,
    /// Indent and bullet, which stay.
    pub prefix: String,
    pub done: bool,
    pub text: String,
}

/// The checkbox line at `caret`, when it is not already a link.
pub fn checkbox_line(text: &str, caret: usize) -> Option<Checkbox> {
    let caret = caret.min(text.len());
    let start = text.get(..caret)?.rfind('\n').map_or(0, |i| i + 1);
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let line = text[start..end].trim_end_matches('\r');
    // A cheap look before reading the whole note for code blocks.
    let open = line.find('[')?;
    let mark = line.get(open..open + 3)?;
    if !matches!(mark, "[ ]" | "[x]" | "[X]") {
        return None;
    }
    let number = text[..start].matches('\n').count();
    let task = eco_notes::tasks_in(text)
        .into_iter()
        .find(|t| t.line == number)?;
    let title = line[open + 3..].trim();
    let linked =
        title.starts_with("[[") && title.ends_with("]]") && title.matches("[[").count() == 1;
    (!title.is_empty() && !linked).then(|| Checkbox {
        range: start..start + line.len(),
        prefix: line[..open].to_string(),
        done: task.done,
        text: title.to_string(),
    })
}

impl QuetzalApp {
    pub fn convert_to_task(&mut self, cx: &mut Context<Self>) {
        let (Some(editor), Some(service)) = (self.writable_editor(), self.service.clone()) else {
            return;
        };
        let field = editor.read(cx);
        let Some(line) = checkbox_line(field.text(), field.caret()) else {
            return;
        };
        let original = field.text()[line.range.clone()].to_string();
        let Some(root) = self.tabs.active().map(|t| t.root) else {
            return;
        };
        let project = {
            let vault = service.read();
            let folder = vault.project_folder(root).map(std::path::Path::to_path_buf);
            folder.map(|p| {
                let name = vault
                    .mounted_projects()
                    .into_iter()
                    .find(|r| crate::settings::same_folder(&r.path, &p))
                    .map_or_else(String::new, |r| r.name);
                (p, name)
            })
        };
        let title = crate::eco::file_stem(&line.text);
        let body = if line.text.chars().count() > TITLE_CHARS {
            line.text.clone()
        } else {
            String::new()
        };
        let new = NewTask {
            title,
            status: line.done.then(|| "done".to_string()),
            body,
            ..NewTask::default()
        };
        let vault = self.vault_dir.clone();
        let dir = match &project {
            Some((p, _)) => p.join(".selachi").join("notes").join("tareas"),
            None => vault.join("Tareas"),
        };
        let done = self.tasks.writers.run(&dir, move |store| {
            let folder = project.as_ref().map(|(p, _)| p.as_path());
            checked_dir(&vault, folder).map_err(TaskError::Invalid)?;
            if let Some((path, name)) = &project {
                quetzal_mcp::ensure_project_id(path, name);
            }
            store.create(vec![new], &Actor::User, &now())
        });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(Ok(created)) => {
                    if let Some(task) = created.first() {
                        app.link_line(&editor, &original, &line.prefix, &task.title, cx);
                        app.index_written(vec![task.path.clone()], cx);
                    }
                }
                Ok(Err(e)) => {
                    app.toast(Toast::error(format!("No se pudo crear la tarea: {e}")), cx);
                }
                Err(_) => {}
            });
        })
        .detach();
    }

    /// Writes the link where the line was, as one undo step, if the line is still there.
    fn link_line(
        &mut self,
        editor: &Entity<TextField>,
        original: &str,
        prefix: &str,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let text = editor.read(cx).text().to_string();
        let Some(at) = text.find(original) else {
            self.toast(
                Toast::warning(format!("Tarea «{title}» creada; la línea había cambiado")),
                cx,
            );
            return;
        };
        let new = format!("{prefix}[[{title}]]");
        let caret = at + new.len();
        editor.update(cx, |field, cx| {
            field.apply_edit(
                TypedEdit {
                    range: at..at + original.len(),
                    text: new,
                    selection: caret..caret,
                },
                cx,
            );
        });
        self.toast(Toast::success(format!("Tarea creada: {title}")), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_loose_checkboxes_outside_code() {
        let text = "uno\n  - [ ] Comprar pan\n- [x] [[Ya]]\n```\n- [ ] código\n```\n- texto\n";
        let at = |part: &str| checkbox_line(text, text.find(part).unwrap());
        let found = at("Comprar").unwrap();
        assert_eq!(&text[found.range.clone()], "  - [ ] Comprar pan");
        assert_eq!((found.prefix.as_str(), found.done), ("  - ", false));
        assert_eq!(found.text, "Comprar pan");
        assert_eq!(at("[[Ya]]"), None);
        assert_eq!(at("código"), None);
        assert_eq!(at("texto"), None);
        assert_eq!(at("uno"), None);
    }
}

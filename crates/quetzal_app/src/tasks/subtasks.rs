//! The subtasks of a task are the checklist of its description. Pure edits of that text; line
//! endings are kept and code fences never count.

use eco_notes::{fenced_lines, set_task_done, tasks_in};
use gpui::Context;

use super::Pick;
use crate::app::QuetzalApp;

/// Flips the checkbox on `line`; `None` when that line is not a subtask.
pub fn toggle(body: &str, line: usize) -> Option<String> {
    let done = tasks_in(body).iter().find(|t| t.line == line)?.done;
    set_task_done(body, line, !done)
}

fn leading(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

/// Adds `text` as the last item of the checklist, after whatever hangs from the last one; with
/// no checklist yet, starts one at the end. `None` when there is nothing to add.
pub fn add(body: &str, text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    let eol = if body.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let tasks = tasks_in(body);
    let top = tasks.iter().map(|t| t.indent).min();
    let last = tasks.iter().rev().find(|t| Some(t.indent) == top);
    let (at, indent, gap) = match last {
        Some(task) => {
            let mut at = task.line + 1;
            while lines
                .get(at)
                .is_some_and(|l| !l.trim().is_empty() && leading(l) > task.indent)
            {
                at += 1;
            }
            let indent = lines[task.line].get(..task.indent).unwrap_or_default();
            (at, indent, false)
        }
        None => {
            // Inside an unclosed fence it would be code.
            let at = fenced_lines(body).1.unwrap_or(lines.len());
            let gap = at > 0 && !lines[at - 1].trim().is_empty();
            (at, "", gap)
        }
    };
    let mut out = lines[..at].concat();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(eol);
    }
    if gap {
        out.push_str(eol);
    }
    out.push_str(indent);
    out.push_str("- [ ] ");
    out.push_str(&text);
    // A body without a final line break keeps it that way.
    if at < lines.len() || body.ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str(&lines[at..].concat());
    Some(out)
}

impl QuetzalApp {
    /// Changes the description through the editor, so it saves and conflicts like typing does.
    fn edit_description(
        &mut self,
        change: impl FnOnce(&str) -> Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(detail) = self.tasks.detail.as_ref().filter(|d| !d.missing) else {
            return false;
        };
        if detail.doc.in_conflict() {
            self.notify_user("Resuelve los cambios sin guardar de la tarea", cx);
            return false;
        }
        let editor = detail.editor.clone();
        let text = editor.read(cx).text().to_string();
        let Some(next) = change(&text) else {
            return false;
        };
        editor.update(cx, |f, cx| f.replace_range(0..text.len(), &next, cx));
        if let Some(detail) = &mut self.tasks.detail {
            detail.doc.edited(&next);
        }
        self.highlight(&editor, cx);
        self.save_detail(cx);
        cx.notify();
        true
    }

    pub fn toggle_subtask(&mut self, line: usize, cx: &mut Context<Self>) {
        self.edit_description(|text| toggle(text, line), cx);
    }

    /// Adds what the field has and leaves it open for the next one.
    pub fn add_subtask(&mut self, cx: &mut Context<Self>) {
        let detail = self.tasks.detail.as_ref();
        let picker = detail.and_then(|d| d.picker.as_ref());
        let Some(field) = picker
            .filter(|p| p.kind == Pick::Subtask)
            .map(|p| p.field.clone())
        else {
            return;
        };
        let new = field.read(cx).text().to_string();
        if self.edit_description(|text| add(text, &new), cx) {
            field.update(cx, |f, cx| f.set_text("", cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_a_checklist_when_there_is_none() {
        assert_eq!(add("", "a").as_deref(), Some("- [ ] a"));
        assert_eq!(add("Texto", "a").as_deref(), Some("Texto\n\n- [ ] a"));
        assert_eq!(
            add("Texto\n", " a \n b ").as_deref(),
            Some("Texto\n\n- [ ] a b\n")
        );
        assert_eq!(add("Texto\n\n", "a").as_deref(), Some("Texto\n\n- [ ] a\n"));
        assert_eq!(add("Texto", "  "), None);
    }

    #[test]
    fn goes_after_the_last_item_and_what_hangs_from_it() {
        let body = "- [x] uno\n- [ ] dos\n  - [ ] hija\n  nota\n\nFin\n";
        assert_eq!(
            add(body, "tres").as_deref(),
            Some("- [x] uno\n- [ ] dos\n  - [ ] hija\n  nota\n- [ ] tres\n\nFin\n")
        );
    }

    #[test]
    fn keeps_crlf() {
        assert_eq!(
            add("- [ ] a\r\nfin\r\n", "b").as_deref(),
            Some("- [ ] a\r\n- [ ] b\r\nfin\r\n")
        );
        assert_eq!(
            toggle("- [ ] a\r\n- [ ] b\r\n", 1).as_deref(),
            Some("- [ ] a\r\n- [x] b\r\n")
        );
    }

    #[test]
    fn fenced_lines_are_not_subtasks() {
        let body = "```\n- [ ] no\n```\n";
        assert_eq!(toggle(body, 1), None);
        assert_eq!(
            add(body, "sí").as_deref(),
            Some("```\n- [ ] no\n```\n\n- [ ] sí\n")
        );
        assert_eq!(
            add("hola\n```\nsin cerrar\n", "sí").as_deref(),
            Some("hola\n\n- [ ] sí\n```\nsin cerrar\n")
        );
    }

    #[test]
    fn toggles_nested_items() {
        let body = "- [ ] a\n  - [x] b\n";
        assert_eq!(toggle(body, 1).as_deref(), Some("- [ ] a\n  - [ ] b\n"));
        assert_eq!(toggle(body, 7), None);
    }
}

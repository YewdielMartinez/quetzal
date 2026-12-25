//! The editor's formatting actions on top of `eco_notes`: the format bar, the `/` menu, clicks
//! on checkboxes and links, and tables. Pure: text and byte offsets in, one [`Edit`] out.

use std::ops::Range;

use eco_notes::{
    add_table_row, apply_command, continue_list, insert_table, realign_table, table_tab,
    toggle_code, toggle_heading, toggle_inline, toggle_link, toggle_list, Command, Edit, ListKind,
};
use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::markdown::{link_of, Link};

pub fn apply(text: &str, edit: &Edit) -> String {
    let mut out = text.to_string();
    out.replace_range(edit.range.clone(), &edit.text);
    out
}

/// The smallest single replacement that turns `old` into `new`.
fn diff(old: &str, new: &str, selection: Range<usize>) -> Edit {
    let mut head = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = old.as_bytes()[head..]
        .iter()
        .rev()
        .zip(new.as_bytes()[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    Edit::new(
        head..old.len() - tail,
        &new[head..new.len() - tail],
        selection,
    )
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Inside a fenced block or an inline code span.
pub fn in_code(text: &str, at: usize) -> bool {
    let start = line_start(text, at);
    let fences = text[..start]
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            l.starts_with("```") || l.starts_with("~~~")
        })
        .count();
    fences % 2 == 1 || text[start..at].matches('`').count() % 2 == 1
}

// ---- format bar and shortcuts ------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Code,
    Heading,
    Link,
    List,
    Task,
}

impl Format {
    pub const ALL: [Format; 7] = [
        Format::Bold,
        Format::Italic,
        Format::Code,
        Format::Heading,
        Format::Link,
        Format::List,
        Format::Task,
    ];
}

/// The selection without the spaces at its ends: `**word **` is not bold.
fn trimmed(text: &str, sel: Range<usize>) -> Range<usize> {
    let inner = &text[sel.clone()];
    let start = sel.start + (inner.len() - inner.trim_start().len());
    let end = start + inner.trim().len();
    if start == end {
        sel
    } else {
        start..end
    }
}

/// The bytes of each selected line after its list, quote or heading marker.
fn contents(text: &str, sel: Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = line_start(text, sel.start);
    loop {
        let end = line_end(text, at);
        let line = &text[at..end];
        let rest = line.trim_start();
        let marker = [
            "- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "> ", "###### ", "##### ", "#### ", "### ",
            "## ", "# ",
        ]
        .iter()
        .find(|m| rest.starts_with(**m))
        .map_or_else(
            || {
                let digits =
                    rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                if digits > 0 && rest[digits..].starts_with(". ") {
                    digits + 2
                } else {
                    0
                }
            },
            |m| m.len(),
        );
        let from = (at + line.len() - rest.len() + marker).max(sel.start);
        let to = end.min(sel.end);
        if from < to && !text[from..to].trim().is_empty() {
            out.push(trimmed(text, from..to));
        }
        if end >= sel.end || end >= text.len() {
            return out;
        }
        at = end + 1;
    }
}

fn marked(text: &str, range: Range<usize>, mark: &str) -> bool {
    toggle_inline(text, range, mark).is_some_and(|e| e.text.len() < e.range.len())
}

fn inline(text: &str, sel: Range<usize>, mark: &str) -> Option<Edit> {
    let sel = trimmed(text, sel);
    if !text[sel.clone()].contains('\n') {
        return toggle_inline(text, sel, mark);
    }
    let lines = contents(text, sel.clone());
    let all = lines.iter().all(|l| marked(text, l.clone(), mark));
    let mut new = text.to_string();
    let mut end = sel.end;
    // From the last line up, so the earlier offsets stay valid.
    for line in lines.into_iter().rev() {
        if marked(text, line.clone(), mark) != all {
            continue;
        }
        let edit = toggle_inline(&new, line, mark)?;
        end = (end + edit.text.len()).saturating_sub(edit.range.len());
        new = apply(&new, &edit);
    }
    Some(diff(text, &new, sel.start..end))
}

/// The same selection after an edit that only changed line markers.
fn keep_selection(text: &str, sel: Range<usize>, edit: Edit) -> Edit {
    let new = apply(text, &edit);
    let start = line_start(text, sel.start);
    let old_first = line_end(text, start) - start;
    let new_first = line_end(&new, start) - start;
    let from = (sel.start + new_first).saturating_sub(old_first).max(start);
    let to = (sel.end + new.len()).saturating_sub(text.len()).max(from);
    let floor = |mut at: usize| {
        at = at.min(new.len());
        while !new.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let selection = if sel.is_empty() {
        floor(from)..floor(from)
    } else {
        floor(from)..floor(to)
    };
    Edit::new(edit.range, edit.text, selection)
}

fn heading_level(line: &str) -> Option<u8> {
    let line = line.trim_start();
    let hashes = line.len() - line.trim_start_matches('#').len();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with(' ')).then_some(hashes as u8)
}

fn kind_of(line: &str) -> Option<ListKind> {
    let line = line.trim_start();
    let task = ["- ", "* "].iter().any(|b| {
        line.strip_prefix(b)
            .is_some_and(|t| ["[ ]", "[x]", "[X]"].iter().any(|m| t.starts_with(m)))
    });
    if task {
        Some(ListKind::Task)
    } else if line.starts_with("- ") || line.starts_with("* ") {
        Some(ListKind::Bullet)
    } else if line.starts_with("> ") {
        Some(ListKind::Quote)
    } else {
        None
    }
}

fn all_lines(text: &str, sel: Range<usize>, kind: ListKind) -> bool {
    let start = line_start(text, sel.start);
    let probe = if sel.end > sel.start {
        sel.end - 1
    } else {
        sel.end
    };
    let mut end = probe;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[start..line_end(text, end)]
        .split('\n')
        .all(|l| kind_of(l) == Some(kind))
}

/// Whether the selection already has the format (the button shows it pressed).
pub fn is_active(text: &str, sel: Range<usize>, format: Format) -> bool {
    let inline_on = |mark: &str| {
        let sel = trimmed(text, sel.clone());
        if text[sel.clone()].contains('\n') {
            let lines = contents(text, sel);
            !lines.is_empty() && lines.into_iter().all(|l| marked(text, l, mark))
        } else {
            marked(text, sel, mark)
        }
    };
    match format {
        Format::Bold => inline_on("**"),
        Format::Italic => inline_on("*"),
        Format::Code => inline_on("`"),
        Format::Heading => {
            let start = line_start(text, sel.start);
            heading_level(&text[start..line_end(text, start)]).is_some()
        }
        Format::Link => {
            toggle_link(text, sel.clone(), None).is_some_and(|e| e.text.len() < e.range.len())
        }
        Format::List => all_lines(text, sel, ListKind::Bullet),
        Format::Task => all_lines(text, sel, ListKind::Task),
    }
}

/// Puts the format on the selection, or takes it off.
pub fn toggle(text: &str, sel: Range<usize>, format: Format) -> Option<Edit> {
    let edit = match format {
        Format::Bold => return inline(text, sel, "**"),
        Format::Italic => return inline(text, sel, "*"),
        Format::Code => {
            let sel = trimmed(text, sel);
            return toggle_code(text, sel);
        }
        Format::Link => {
            let sel = trimmed(text, sel);
            let edit = toggle_link(text, sel, None)?;
            // The placeholder is what has to be replaced: select it.
            return Some(match edit.text.strip_suffix("](url)") {
                Some(head) => {
                    let url = edit.range.start + head.len() + 2;
                    Edit::new(edit.range, edit.text, url..url + 3)
                }
                None => edit,
            });
        }
        Format::Heading => {
            let start = line_start(text, sel.start);
            let level = heading_level(&text[start..line_end(text, start)]).unwrap_or(2);
            toggle_heading(text, sel.clone(), level)?
        }
        Format::List => toggle_list(text, sel.clone(), ListKind::Bullet)?,
        Format::Task => toggle_list(text, sel.clone(), ListKind::Task)?,
    };
    Some(keep_selection(text, sel, edit))
}

/// Ctrl+Shift+7. Windows reports the shifted symbol of the key, which depends on the layout.
pub fn is_list_shortcut(key: &str, control: bool, shift: bool, alt: bool) -> bool {
    control && !alt && (matches!(key, "&" | "/") || (key == "7" && shift))
}

// ---- `/` menu ----------------------------------------------------------------------------

/// Applies a `/` command typed at `slash`, at the start of a line or in the middle of one.
pub fn slash_edit(
    text: &str,
    slash: usize,
    caret: usize,
    command: Command,
    today: &str,
) -> Option<Edit> {
    let start = line_start(text, slash);
    let at_start = text[start..slash].trim().is_empty();
    let head = text[..slash].trim_end_matches([' ', '\t']);
    let tail = &text[caret..];
    match command {
        Command::NoteLink => {
            let to = slash + 2;
            Some(Edit::new(slash..caret, "[[]]", to..to))
        }
        Command::Table => {
            let (mut bare, at) = if at_start {
                (format!("{}{tail}", &text[..slash]), slash)
            } else {
                (format!("{head}\n{tail}"), head.len() + 1)
            };
            let table = insert_table(&bare, at, 3, 2);
            bare = apply(&bare, &table);
            Some(diff(text, &bare, table.selection))
        }
        Command::Separator if at_start => {
            let edit = apply_command(text, caret, command, today)?;
            // Right under a paragraph `---` would turn it into a heading.
            let above = text[..start].strip_suffix('\n').unwrap_or("");
            let above = above.rsplit('\n').next().unwrap_or("");
            if above.trim().is_empty() {
                return Some(edit);
            }
            let to = edit.selection.start + 1;
            Some(Edit::new(edit.range, format!("\n{}", edit.text), to..to))
        }
        _ if at_start => apply_command(text, caret, command, today),
        Command::Today | Command::Link => {
            let edit = apply_command(&text[slash..], caret - slash, command, today)?;
            let shift = |r: Range<usize>| r.start + slash..r.end + slash;
            Some(Edit::new(
                shift(edit.range),
                edit.text,
                shift(edit.selection),
            ))
        }
        Command::Code | Command::Separator => {
            let (block, inside) = if command == Command::Code {
                ("\n```\n\n```", 5)
            } else {
                ("\n\n---", 5)
            };
            let new = format!("{head}{block}{tail}");
            let to = head.len() + inside;
            Some(diff(text, &new, to..to))
        }
        _ => {
            // The whole line takes the marker.
            let bare = format!("{head}{tail}");
            let line = start..line_end(&bare, start);
            let current = &bare[line.clone()];
            let marker = match command {
                Command::Heading1 => (heading_level(current) != Some(1))
                    .then(|| toggle_heading(&bare, line.start..line.start, 1)),
                Command::Heading2 => (heading_level(current) != Some(2))
                    .then(|| toggle_heading(&bare, line.start..line.start, 2)),
                Command::Heading3 => (heading_level(current) != Some(3))
                    .then(|| toggle_heading(&bare, line.start..line.start, 3)),
                Command::Bullet => (kind_of(current) != Some(ListKind::Bullet))
                    .then(|| toggle_list(&bare, line.start..line.start, ListKind::Bullet)),
                Command::Task => (kind_of(current) != Some(ListKind::Task))
                    .then(|| toggle_list(&bare, line.start..line.start, ListKind::Task)),
                Command::Quote => (kind_of(current) != Some(ListKind::Quote))
                    .then(|| toggle_list(&bare, line.start..line.start, ListKind::Quote)),
                _ => return None,
            };
            let new = match marker.flatten() {
                Some(edit) => apply(&bare, &edit),
                None => bare,
            };
            let end = line_end(&new, start);
            Some(diff(text, &new, end..end))
        }
    }
}

// ---- clicks ------------------------------------------------------------------------------

/// The `[ ]` or `[x]` of the task line at `at`, when `at` is on or before it.
pub fn checkbox_at(text: &str, at: usize) -> Option<Range<usize>> {
    let start = line_start(text, at);
    let line = &text[start..line_end(text, at)];
    if kind_of(line) != Some(ListKind::Task) || in_code(text, start) {
        return None;
    }
    let open = start + line.find('[')?;
    (at <= open + 3).then_some(open..open + 3)
}

/// The link or `[[note]]` around `at`.
pub fn link_at(text: &str, at: usize) -> Option<(Range<usize>, Link)> {
    let options = Options::ENABLE_WIKILINKS | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        if let Event::Start(Tag::Link {
            link_type,
            dest_url,
            ..
        }) = event
        {
            if range.contains(&at) {
                return Some((range, link_of(link_type, &dest_url)));
            }
        }
    }
    // A bare address.
    if in_code(text, at) {
        return None;
    }
    let start = text[..at]
        .rfind(|c: char| c.is_whitespace() || c == '<')
        .map_or(0, |i| {
            i + text[i..].chars().next().map_or(1, char::len_utf8)
        });
    let end = text[at..]
        .find(|c: char| c.is_whitespace() || c == '>')
        .map_or(text.len(), |i| at + i);
    let word = text[start..end].trim_end_matches(['.', ',', ';', ':', ')']);
    ["http://", "https://"]
        .iter()
        .any(|p| word.starts_with(p))
        .then(|| (start..start + word.len(), Link::Web(word.to_string())))
}

// ---- tables ------------------------------------------------------------------------------

/// The bytes of the table around `caret`. Runs on every caret move, so it only reads the lines
/// of the table (and what `in_code` needs).
pub fn table_at(text: &str, caret: usize) -> Option<Range<usize>> {
    // The same rule as `eco_notes::in_table`, without rescanning the note for every row.
    let row = |at: usize| {
        let line = text[at..line_end(text, at)].trim();
        line.starts_with('|') && line.matches('|').count() >= 2
    };
    let mut start = line_start(text, caret);
    if !row(start) || in_code(text, start) {
        return None;
    }
    while start > 0 && row(line_start(text, start - 1)) {
        start = line_start(text, start - 1);
    }
    let mut end = line_end(text, caret);
    while end < text.len() && row(end + 1) {
        end = line_end(text, end + 1);
    }
    Some(start..end)
}

/// Enter in a list, a table or anywhere else (`None`: an ordinary line break).
pub fn enter_edit(text: &str, caret: usize) -> Option<Edit> {
    if let Some(edit) = enter_in_table(text, caret) {
        return Some(edit);
    }
    let start = line_start(text, caret);
    if in_code(text, start) {
        return None;
    }
    // Before the marker, Enter only opens a line above.
    let line = &text[start..line_end(text, caret)];
    let content = contents(text, start..start + line.len())
        .first()
        .map_or(start + line.len(), |r| r.start);
    let edit = continue_list(text, caret)?;
    (edit.text.is_empty() || caret >= content).then_some(edit)
}

/// Tab and Shift+Tab between cells.
pub fn tab_in_table(text: &str, caret: usize, backward: bool) -> Option<Edit> {
    table_at(text, caret)?;
    let mut edit = table_tab(text, caret, backward)?;
    if edit.is_noop() {
        // In an empty cell the caret goes one space in, not against the closing bar.
        let at = edit.selection.start;
        if text[at..].starts_with('|') {
            if let Some(pipe) = text[..at].rfind('|') {
                if text[pipe + 1..at].trim().is_empty() && at > pipe + 1 {
                    let to = pipe + 2;
                    edit = Edit::new(to..to, "", to..to);
                }
            }
        }
    }
    Some(edit)
}

/// Enter in a table: a new row, or leaving the table from an empty last row.
pub fn enter_in_table(text: &str, caret: usize) -> Option<Edit> {
    let table = table_at(text, caret)?;
    if caret == table.start {
        return None;
    }
    let start = line_start(text, caret);
    let end = line_end(text, caret);
    let empty = text[start..end]
        .chars()
        .all(|c| c == '|' || c.is_whitespace());
    let rows = text[table.clone()].lines().count();
    if empty && end == table.end && rows > 2 {
        // The empty row becomes the line after the table, with a blank one between.
        let kept = realign_table(&text[table.start..start - 1]);
        let new = format!("{}{kept}\n\n{}", &text[..table.start], &text[end..]);
        let to = table.start + kept.len() + 2;
        return Some(diff(text, &new, to..to));
    }
    add_table_row(text, caret)
}

#[cfg(test)]
#[path = "format_ops_tests.rs"]
mod tests;

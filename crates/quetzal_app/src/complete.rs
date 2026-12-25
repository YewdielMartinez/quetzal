//! Autocomplete for `[[`, `#` and `@`: finding the token under the caret, ranking candidates and
//! the edit that accepts one. Pure.

use std::ops::Range;

use mk_ui::command_palette::fuzzy_match;

use crate::live::is_tag_char;

pub const MAX_ROWS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Note,
    Tag,
    At,
    /// The `/` menu.
    Slash,
    /// The template list that the `/` menu opens.
    Template,
}

/// The token being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    pub kind: Kind,
    /// Byte of `[[`, `#` or `@`.
    pub start: usize,
    /// Byte where the typed query starts.
    pub from: usize,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    pub detail: String,
    /// Also searched, after the label.
    pub keys: String,
    pub insert: String,
    /// A whiteboard, which shows with its icon.
    pub board: bool,
}

pub fn detect(text: &str, caret: usize) -> Option<Trigger> {
    let before = text.get(..caret)?;
    let line_at = before.rfind('\n').map_or(0, |i| i + 1);
    let line = &before[line_at..];
    if in_code(&before[..line_at], line) {
        return None;
    }
    wiki(line, line_at)
        .or_else(|| slash(line, line_at))
        .or_else(|| symbol(line, line_at))
}

/// Inside a fenced block, or after an unpaired backtick of the line.
fn in_code(above: &str, line: &str) -> bool {
    let fences = above
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            l.starts_with("```") || l.starts_with("~~~")
        })
        .count();
    fences % 2 == 1 || line.matches('`').count() % 2 == 1
}

fn wiki(line: &str, line_at: usize) -> Option<Trigger> {
    let open = line.rfind("[[")?;
    let query = &line[open + 2..];
    if query.len() > 80 || query.contains(['[', ']', '|', '#']) {
        return None;
    }
    Some(Trigger {
        kind: Kind::Note,
        start: line_at + open,
        from: line_at + open + 2,
        query: query.to_string(),
    })
}

/// What the `/` menu writes to show the templates.
pub const TEMPLATE_QUERY: &str = "plantilla ";

/// `/command` at the start of a line or after a space.
fn slash(line: &str, line_at: usize) -> Option<Trigger> {
    let at = line.rfind('/')?;
    let opens = line[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let query = &line[at + 1..];
    if !opens || query.len() > 40 || query.starts_with(char::is_whitespace) {
        return None;
    }
    let (kind, from) = match query.strip_prefix(TEMPLATE_QUERY) {
        Some(_) => (Kind::Template, at + 1 + TEMPLATE_QUERY.len()),
        None => (Kind::Slash, at + 1),
    };
    Some(Trigger {
        kind,
        start: line_at + at,
        from: line_at + from,
        query: line[from..].to_string(),
    })
}

/// `#tag` or `@name` at the start of a word.
fn symbol(line: &str, line_at: usize) -> Option<Trigger> {
    let (at, symbol) = line
        .char_indices()
        .rev()
        .find(|&(_, c)| !(is_tag_char(c) || c == '.'))?;
    let query = &line[at + symbol.len_utf8()..];
    let kind = match symbol {
        '#' if !query.contains('.') => Kind::Tag,
        '@' => Kind::At,
        _ => return None,
    };
    let word_start = line[..at]
        .chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || c == '(');
    // A bare `#` opening a line is probably a heading being typed.
    let heading = kind == Kind::Tag && query.is_empty() && line[..at].trim().is_empty();
    if !word_start || heading {
        return None;
    }
    Some(Trigger {
        kind,
        start: line_at + at,
        from: line_at + at + 1,
        query: query.to_string(),
    })
}

/// Indices into `items` with the matched bytes of each label, best first.
pub fn rank(items: &[Candidate], query: &str) -> Vec<(usize, Vec<usize>)> {
    let query = query.trim();
    let mut hits: Vec<(i32, usize, Vec<usize>)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match fuzzy_match(query, &item.label) {
            // A label match outranks any match of the other keys.
            Some(m) => Some((m.score.saturating_add(1000), i, m.positions)),
            None => fuzzy_match(query, &item.keys).map(|m| (m.score, i, Vec::new())),
        })
        .collect();
    hits.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| items[a.1].label.cmp(&items[b.1].label))
    });
    hits.truncate(MAX_ROWS);
    hits.into_iter().map(|(_, i, p)| (i, p)).collect()
}

/// What to replace with what when `insert` is accepted.
pub fn accept(text: &str, trigger: &Trigger, caret: usize, insert: &str) -> (Range<usize>, String) {
    let rest = &text[caret..];
    match trigger.kind {
        // The `/` menu builds its own edit.
        Kind::At | Kind::Slash | Kind::Template => (trigger.start..caret, insert.to_string()),
        Kind::Tag => {
            let tail = rest.find(|c| !is_tag_char(c)).unwrap_or(rest.len());
            (trigger.from..caret + tail, insert.to_string())
        }
        Kind::Note => {
            let line = rest.split('\n').next().unwrap_or("");
            // The rest of an already closed link goes too; its alias stays.
            let closing = line
                .find("]]")
                .map(|at| &line[..at])
                .filter(|inside| !inside.contains(['[', ']']));
            match closing {
                Some(inside) => match inside.find('|') {
                    Some(pipe) => (trigger.from..caret + pipe, insert.to_string()),
                    None => (
                        trigger.from..caret + inside.len() + 2,
                        format!("{insert}]]"),
                    ),
                },
                None => (trigger.from..caret, format!("{insert}]]")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Detects at the `|`.
    fn at(marked: &str) -> Option<(Kind, String)> {
        let caret = marked.find('|').unwrap();
        let text = marked.replacen('|', "", 1);
        detect(&text, caret).map(|t| (t.kind, t.query))
    }

    fn found(kind: Kind, query: &str) -> Option<(Kind, String)> {
        Some((kind, query.to_string()))
    }

    #[test]
    fn wikilink_token() {
        assert_eq!(at("ver [[|"), found(Kind::Note, ""));
        assert_eq!(at("ver [[Mi no|"), found(Kind::Note, "Mi no"));
        assert_eq!(at("ver [[Mi|]]"), found(Kind::Note, "Mi"));
        assert_eq!(at("[[a]] |"), None);
        assert_eq!(detect("[[a|b]] x", 9), None);
        assert_eq!(at("[[uno\ndos|"), None);
        assert_eq!(at("[|"), None);
    }

    #[test]
    fn tag_token() {
        assert_eq!(at("hola #|"), found(Kind::Tag, ""));
        assert_eq!(at("(#db/s|"), found(Kind::Tag, "db/s"));
        assert_eq!(at("#id|"), found(Kind::Tag, "id"));
        // A bare `#` at the start of a line is probably a heading being typed.
        assert_eq!(at("#|"), None);
        assert_eq!(at("x\n##|"), None);
        assert_eq!(at("# Título|"), None);
        assert_eq!(at("a#b|"), None);
        assert_eq!(at("#tag |"), None);
    }

    #[test]
    fn at_token() {
        assert_eq!(at("con @|"), found(Kind::At, ""));
        assert_eq!(at("@cli|"), found(Kind::At, "cli"));
        assert_eq!(at("correo a@b.co|"), None);
    }

    #[test]
    fn slash_token() {
        assert_eq!(at("/|"), found(Kind::Slash, ""));
        assert_eq!(at("  /tar|"), found(Kind::Slash, "tar"));
        assert_eq!(at("leche 🥛 /|"), found(Kind::Slash, ""));
        assert_eq!(at("# /ta|"), found(Kind::Slash, "ta"));
        assert_eq!(at("/plantilla re|"), found(Kind::Template, "re"));
        assert_eq!(at("y/o|"), None);
        assert_eq!(at("https://a.com/|"), None);
        assert_eq!(at("[a](/ruta|"), None);
        assert_eq!(at("a / b|"), None);
        assert_eq!(at("`x /|"), None);
        assert_eq!(at("```\n/|"), None);
        assert_eq!(at("#db/s|"), found(Kind::Tag, "db/s"));
        assert_eq!(at("[[carpeta /x|"), found(Kind::Note, "carpeta /x"));
    }

    #[test]
    fn nothing_inside_code() {
        assert_eq!(at("`#a|`"), None);
        assert_eq!(at("```\n[[x|"), None);
        assert_eq!(at("```\n```\n[[x|"), found(Kind::Note, "x"));
        assert_eq!(at("`a` #b|"), found(Kind::Tag, "b"));
    }

    fn item(label: &str, keys: &str) -> Candidate {
        Candidate {
            label: label.into(),
            detail: String::new(),
            keys: keys.into(),
            insert: label.into(),
            board: false,
        }
    }

    #[test]
    fn ranking_prefers_the_label_and_caps_the_rows() {
        let items = [
            item("Zeta", "alfa-file"),
            item("Alfabeto", ""),
            item("Beta", ""),
            item("Alfa", ""),
        ];
        let names = |q: &str| -> Vec<&str> {
            rank(&items, q)
                .iter()
                .map(|(i, _)| items[*i].label.as_str())
                .collect()
        };
        assert_eq!(names("alfa"), ["Alfa", "Alfabeto", "Zeta"]);
        assert_eq!(names(""), ["Alfa", "Alfabeto", "Beta", "Zeta"]);
        assert!(names("qqq").is_empty());
        assert_eq!(rank(&items, "bet")[0].1, [0, 1, 2]);
        let many: Vec<_> = (0..20).map(|i| item(&format!("n{i:02}"), "")).collect();
        assert_eq!(rank(&many, "n").len(), MAX_ROWS);
    }

    /// Accepts `insert` at the `|` and returns the new text with the caret.
    fn accepted(marked: &str, insert: &str) -> String {
        let caret = marked.find('|').unwrap();
        let mut text = marked.replacen('|', "", 1);
        let trigger = detect(&text, caret).unwrap();
        let (range, with) = accept(&text, &trigger, caret, insert);
        let end = range.start + with.len();
        text.replace_range(range, &with);
        text.insert(end, '|');
        text
    }

    #[test]
    fn accepting_a_note_closes_the_link_once() {
        assert_eq!(accepted("a [[Al| b", "Alfa"), "a [[Alfa]]| b");
        assert_eq!(accepted("[[Al|]] b", "Alfa"), "[[Alfa]]| b");
        assert_eq!(accepted("[[Al|viejo]] b", "Alfa"), "[[Alfa]]| b");
        assert_eq!(accepted("[[Al|x|alias]]", "Alfa"), "[[Alfa||alias]]");
        assert_eq!(accepted("[[Al| y [[otra]]", "Alfa"), "[[Alfa]]| y [[otra]]");
    }

    #[test]
    fn accepting_a_tag_or_a_mention() {
        assert_eq!(accepted("x #pro|yecto y", "proyecto"), "x #proyecto| y");
        assert_eq!(
            accepted("con @cli| y", "[clientes](dronte://a/b/clientes)"),
            "con [clientes](dronte://a/b/clientes)| y"
        );
    }
}

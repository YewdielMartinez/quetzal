//! Text analysis on top of `eco_notes`: front-matter fields, code masking, tags and URIs.

use std::ops::Range;

/// The front-matter fields and the body of a file.
///
/// `eco_notes` reads strict `key: value` blocks. Blocks it rejects because they use YAML lists,
/// comments or blank lines (common in Obsidian) are read here. The body is always a suffix of
/// `raw`, so writers can keep everything before it untouched.
pub(crate) fn split(raw: &str) -> (Vec<(String, String)>, &str) {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let (_, body) = eco_notes::parse(text);
    if body.len() < text.len() {
        let block = &text[..text.len() - body.len()];
        return (fields(block).unwrap_or_default(), body);
    }
    let mut lines = text.split_inclusive('\n');
    if lines.next().map(str::trim_end) == Some("---") {
        let mut end = text.find('\n').map_or(text.len(), |i| i + 1);
        for line in lines {
            let start = end;
            end += line.len();
            if line.trim_end() == "---" {
                if let Some(found) = fields(&text[..start]).filter(|f| !f.is_empty()) {
                    return (found, &text[end..]);
                }
                break;
            }
        }
    }
    (Vec::new(), text)
}

/// Fields of a block (delimiter lines ignored). `None` when a line is not front matter.
/// `- item` lines turn the previous key into a `[a, b]` list.
fn fields(block: &str) -> Option<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    for line in block.lines() {
        let line = line.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || line == "---" {
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            let (_, value) = out.last_mut()?;
            if items.is_empty() && !value.is_empty() {
                return None;
            }
            items.push(item.trim().to_string());
            *value = format!("[{}]", items.join(", "));
            continue;
        }
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let (key, value) = line.split_once(':')?;
        let valid = key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if key.is_empty() || !valid {
            return None;
        }
        items.clear();
        out.push((key.to_string(), value.trim().to_string()));
    }
    Some(out)
}

pub(crate) fn unquote(value: &str) -> &str {
    let value = value.trim();
    ['"', '\'']
        .iter()
        .find_map(|&q| value.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(value)
}

/// The unquoted, non-empty value of `key`.
pub(crate) fn field<'a>(front: &'a [(String, String)], key: &str) -> Option<&'a str> {
    front
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| unquote(v))
        .filter(|v| !v.is_empty())
}

fn blank(out: &mut String, text: &str) {
    for c in text.chars() {
        if c == '\n' || c == '\r' {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    }
}

/// `body` with fenced blocks and inline code replaced by spaces. Byte offsets are unchanged.
pub(crate) fn mask_code(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut fence: Option<(char, usize)> = None;
    for line in body.split_inclusive('\n') {
        let t = line.trim();
        let mark = t.chars().next().filter(|&c| c == '`' || c == '~');
        let run = mark.map_or(0, |m| t.chars().take_while(|&c| c == m).count());
        if let Some((m, n)) = fence {
            if mark == Some(m) && run >= n && t[run..].trim().is_empty() {
                fence = None;
            }
            blank(&mut out, line);
        } else if let Some(m) = mark.filter(|&m| run >= 3 && !(m == '`' && t[run..].contains('`')))
        {
            fence = Some((m, run));
            blank(&mut out, line);
        } else {
            mask_inline(&mut out, line);
        }
    }
    out
}

fn mask_inline(out: &mut String, line: &str) {
    let ticks = |s: &str| s.bytes().take_while(|&b| b == b'`').count();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        out.push_str(&rest[..start]);
        let n = ticks(&rest[start..]);
        let mut at = start + n;
        let mut close = None;
        while let Some(i) = rest[at..].find('`') {
            let found = at + i;
            let run = ticks(&rest[found..]);
            if run == n {
                close = Some(found + run);
                break;
            }
            at = found + run;
        }
        match close {
            Some(end) => {
                blank(out, &rest[start..end]);
                rest = &rest[end..];
            }
            None => {
                out.push_str(&rest[start..start + n]);
                rest = &rest[start + n..];
            }
        }
    }
    out.push_str(rest);
}

/// Byte ranges of the insides of every `[[...]]`, line by line like `eco_notes::links`.
pub(crate) fn wiki_spans(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut base = 0;
    for line in text.split_inclusive('\n') {
        let mut at = 0;
        while let Some(start) = line[at..].find("[[") {
            let inner = at + start + 2;
            let Some(len) = line[inner..].find("]]") else {
                break;
            };
            out.push(base + inner..base + inner + len);
            at = inner + len + 2;
        }
        base += line.len();
    }
    out
}

/// `masked` without wiki links, Markdown link targets and bare URLs: what reads as plain text.
pub(crate) fn mask_links(masked: &str) -> String {
    let mut ranges: Vec<Range<usize>> = wiki_spans(masked)
        .into_iter()
        .map(|r| r.start - 2..r.end + 2)
        .collect();
    let mut base = 0;
    for line in masked.split_inclusive('\n') {
        let mut at = 0;
        while let Some(mid) = line[at..].find("](") {
            let mid = at + mid;
            let Some(close) = line[mid..].find(')') else {
                break;
            };
            let open = line[..mid].rfind('[').unwrap_or(mid);
            ranges.push(base + open..base + mid + close + 1);
            at = mid + close + 1;
        }
        for word in line.split_whitespace().filter(|w| w.contains("://")) {
            let start = base + (word.as_ptr() as usize - line.as_ptr() as usize);
            ranges.push(start..start + word.len());
        }
        base += line.len();
    }
    ranges.sort_by_key(|r| r.start);
    let mut out = String::with_capacity(masked.len());
    let mut done = 0;
    for r in ranges {
        if r.end <= done {
            continue;
        }
        let start = r.start.max(done);
        out.push_str(&masked[done..start]);
        blank(&mut out, &masked[start..r.end]);
        done = r.end;
    }
    out.push_str(&masked[done..]);
    out
}

fn push_tag(tags: &mut Vec<String>, tag: &str) {
    let tag = tag.trim().trim_start_matches('#').trim_end_matches('/');
    if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
        tags.push(tag.to_string());
    }
}

/// Front-matter `tags` (list or comma separated) followed by the `#tags` of the text.
pub(crate) fn tags(front: &[(String, String)], masked: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(value) = field(front, "tags") {
        let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
        for tag in list.unwrap_or(value).split(',') {
            push_tag(&mut out, unquote(tag));
        }
    }
    let text = mask_links(masked);
    let mut previous = ' ';
    for (i, c) in text.char_indices() {
        if c == '#' && (previous.is_whitespace() || previous == '(') {
            let tag: String = text[i + 1..]
                .chars()
                .take_while(|&c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
                .collect();
            if tag.chars().any(|c| !c.is_ascii_digit()) {
                push_tag(&mut out, &tag);
            }
        }
        previous = c;
    }
    out
}

/// The `dronte://`, `selachi://` and `quetzal://` URIs written in the text.
pub(crate) fn uris(masked: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for scheme in ["dronte://", "selachi://", "quetzal://"] {
        for (start, _) in masked.match_indices(scheme) {
            let uri: String = masked[start..]
                .chars()
                .take_while(|&c| !c.is_whitespace() && !matches!(c, ')' | ']' | '>' | '"' | '|'))
                .collect();
            let uri = uri.trim_end_matches(['.', ',', ';', ':']);
            if uri.len() > scheme.len() && !out.iter().any(|u| u == uri) {
                out.push(uri.to_string());
            }
        }
    }
    out
}

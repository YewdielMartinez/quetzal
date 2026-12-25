//! Walks an `.excalidraw` document without building it: only one element at a time becomes a
//! [`Value`], and everything else (the images in `files` above all) is skipped over.

use serde_json::Value;

fn space(text: &str, at: usize) -> usize {
    let rest = &text.as_bytes()[at..];
    at + rest
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(rest.len())
}

/// Past the closing quote of the string that opens at `at`.
fn string_end(text: &str, at: usize) -> Option<usize> {
    let mut from = at + 1;
    loop {
        // `find` of a char is a memchr: base64 is crossed at once.
        let quote = from + text.get(from..)?.find('"')?;
        let escapes = text.as_bytes()[..quote]
            .iter()
            .rev()
            .take_while(|&&b| b == b'\\')
            .count();
        if escapes % 2 == 0 {
            return Some(quote + 1);
        }
        from = quote + 1;
    }
}

/// Past the value that starts at `at`; `None` when the text ends first.
fn value_end(text: &str, at: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    match bytes.get(at)? {
        b'"' => string_end(text, at),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut i = at;
            while let Some(&b) = bytes.get(i) {
                match b {
                    b'"' => {
                        i = string_end(text, i)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            None
        }
        _ => bytes[at..]
            .iter()
            .position(|&b| matches!(b, b',' | b'}' | b']') || b.is_ascii_whitespace())
            .map(|n| at + n),
    }
}

/// The values between `open` and `close`, each with its key when `open` is `{`.
fn each(
    text: &str,
    at: usize,
    (open, close): (u8, u8),
    mut visit: impl FnMut(&str, usize, usize) -> Option<()>,
) -> Option<()> {
    let bytes = text.as_bytes();
    if *bytes.get(at)? != open {
        return None;
    }
    let mut i = space(text, at + 1);
    while *bytes.get(i)? != close {
        let mut name = "";
        if open == b'{' {
            if bytes[i] != b'"' {
                return None;
            }
            let end = string_end(text, i)?;
            name = &text[i + 1..end - 1];
            i = space(text, end);
            if *bytes.get(i)? != b':' {
                return None;
            }
            i = space(text, i + 1);
        }
        let end = value_end(text, i)?;
        visit(name, i, end)?;
        i = space(text, end);
        match *bytes.get(i)? {
            b',' => i = space(text, i + 1),
            b if b == close => {}
            _ => return None,
        }
    }
    Some(())
}

/// Calls `visit` with each element. `None` when the document is not whole or has no elements.
pub(crate) fn elements(text: &str, mut visit: impl FnMut(&Value)) -> Option<()> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut found = false;
    each(text, space(text, 0), (b'{', b'}'), |name, start, _| {
        if name != "elements" {
            return Some(());
        }
        found = true;
        each(text, start, (b'[', b']'), |_, start, end| {
            visit(&serde_json::from_str(&text[start..end]).ok()?);
            Some(())
        })
    })?;
    found.then_some(())
}

use super::*;

/// The style of the first occurrence of `what`, checked to be the same on all its bytes.
fn style(text: &str, what: &str) -> Style {
    let all = spans(text);
    let at = text.find(what).unwrap();
    let of = |i: usize| {
        all.iter()
            .find(|(r, _)| r.contains(&i))
            .map(|(_, s)| *s)
            .unwrap_or_default()
    };
    let first = of(at);
    for i in at..at + what.len() {
        assert_eq!(of(i), first, "{what:?} byte {i} of {text:?}");
    }
    first
}

fn tone(text: &str, what: &str) -> Tone {
    style(text, what).tone
}

#[test]
fn headings_are_bold_and_accent_with_dim_hashes() {
    let text = "## Título\nplano";
    assert_eq!(tone(text, "## "), Tone::Dim);
    let title = style(text, "Título");
    assert_eq!((title.tone, title.bold), (Tone::Heading, true));
    assert_eq!(style(text, "plano"), Style::default());
}

#[test]
fn emphasis_strike_and_their_markers() {
    let text = "a **neg** *cur* _sub_ ~~no~~ ***ambos***";
    assert!(style(text, "neg").bold);
    assert!(style(text, "cur").italic && !style(text, "cur").bold);
    assert!(style(text, "sub").italic);
    assert!(style(text, "no").strike);
    assert!(style(text, "ambos").bold && style(text, "ambos").italic);
    assert_eq!(tone(text, "**"), Tone::Dim);
    assert_eq!(tone(text, "~~"), Tone::Dim);
    assert_eq!(tone(text, "_"), Tone::Dim);
}

#[test]
fn code_is_tinted_and_nothing_inside_is_markdown() {
    let text = "x `**a** #b` y\n\n```rust\nlet c = 1; // #d [[e]]\n```\n";
    let inline = style(text, "**a** #b");
    assert_eq!((inline.tint, inline.bold), (Tint::Code, false));
    assert_eq!(tone(text, "`"), Tone::Dim);
    assert_eq!(style(text, "let c = 1; // #d [[e]]").tint, Tint::Code);
    assert_eq!(tone(text, "```rust"), Tone::Dim);
}

#[test]
fn wikilinks_markdown_links_and_tags() {
    let text = "[[Nota]] [[dir/b|alias]] [web](https://x.y/#no) #db/sql (#dos) a#tres #1";
    assert_eq!(tone(text, "[["), Tone::Dim);
    assert_eq!(tone(text, "Nota"), Tone::Link);
    assert_eq!(tone(text, "]]"), Tone::Dim);
    assert_eq!(tone(text, "dir/b|"), Tone::Dim);
    assert_eq!(tone(text, "alias"), Tone::Link);
    assert_eq!(tone(text, "web"), Tone::Link);
    assert_eq!(tone(text, "](https://x.y/#no)"), Tone::Dim);
    let tag = style(text, "#db/sql");
    assert_eq!((tag.tone, tag.tint), (Tone::Tag, Tint::Tag));
    assert_eq!(tone(text, "#dos"), Tone::Tag);
    assert_eq!(tone(text, "#tres"), Tone::Text);
    assert_eq!(tone(text, "#1"), Tone::Text);
}

#[test]
fn list_quote_and_task_markers_are_dim() {
    let text = "- uno\n1. dos\n- [x] tres\n> cita\n> más";
    assert_eq!(tone(text, "-"), Tone::Dim);
    assert_eq!(tone(text, "1."), Tone::Dim);
    assert_eq!(tone(text, "[x]"), Tone::Dim);
    assert_eq!(tone(text, "uno"), Tone::Text);
    assert_eq!(tone(text, ">"), Tone::Dim);
    let second = text.rfind('>').unwrap();
    assert!(spans(text)
        .iter()
        .any(|(r, s)| r.contains(&second) && s.tone == Tone::Dim));
}

#[test]
fn segments_are_sorted_disjoint_and_on_char_boundaries() {
    let text = "# Ñandú **é [[ü|ö]]** #año\n- ~~*x*~~ `ç`\n```\nsin cerrar";
    let all = spans(text);
    assert!(!all.is_empty());
    for pair in all.windows(2) {
        assert!(pair[0].0.end <= pair[1].0.start);
    }
    for (r, _) in all {
        assert!(r.start < r.end && r.end <= text.len());
        assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
    }
}

#[test]
fn huge_notes_are_left_alone() {
    assert!(spans(&"**a** ".repeat(MAX_STYLED / 6 + 1)).is_empty());
}

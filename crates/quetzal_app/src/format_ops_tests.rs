use super::*;

/// `|` is the caret; `<` `>` mark a selection.
fn parse(marked: &str) -> (String, Range<usize>) {
    if let Some(start) = marked.find('<') {
        let end = marked.rfind('>').unwrap() - 1;
        let mut text = marked.to_string();
        text.remove(end + 1);
        text.remove(start);
        return (text, start..end);
    }
    let caret = marked.find('^').unwrap();
    (marked.replacen('^', "", 1), caret..caret)
}

fn show(text: &str, edit: &Edit) -> String {
    let mut out = apply(text, edit);
    let sel = edit.selection.clone();
    if sel.is_empty() {
        out.insert(sel.start, '^');
    } else {
        out.insert(sel.end, '>');
        out.insert(sel.start, '<');
    }
    out
}

fn format(marked: &str, format: Format) -> String {
    let (text, sel) = parse(marked);
    show(&text, &toggle(&text, sel, format).unwrap())
}

fn active(marked: &str, format: Format) -> bool {
    let (text, sel) = parse(marked);
    is_active(&text, sel, format)
}

#[test]
fn marks_go_on_and_off_keeping_the_selection() {
    assert_eq!(format("a <niño 🦜 > b", Format::Bold), "a **<niño 🦜>**  b");
    assert_eq!(format("a **<niño>** b", Format::Bold), "a <niño> b");
    assert_eq!(format("**<x>**", Format::Italic), "***<x>***");
    assert_eq!(format("<x>", Format::Code), "`<x>`");
    assert!(active("**<x>**", Format::Bold));
    assert!(!active("**<x>**", Format::Italic));
    assert!(!active("<x>", Format::Bold));
}

#[test]
fn marks_over_several_lines_go_line_by_line() {
    let on = format("- <uno\n- [ ] dos>", Format::Bold);
    assert_eq!(on, "- <**uno**\n- [ ] **dos**>");
    let (text, sel) = parse(&on);
    assert!(is_active(&text, sel.clone(), Format::Bold));
    let off = toggle(&text, sel, Format::Bold).unwrap();
    assert_eq!(apply(&text, &off), "- uno\n- [ ] dos");
}

#[test]
fn line_formats_keep_the_selection_on_the_words() {
    assert_eq!(format("<árbol>", Format::Heading), "## <árbol>");
    assert_eq!(format("# <árbol>", Format::Heading), "<árbol>");
    assert_eq!(format("<uno\ndos>", Format::List), "- <uno\n- dos>");
    assert_eq!(format("- <uno>", Format::Task), "- [ ] <uno>");
    assert!(active("- <uno>", Format::List));
    assert!(!active("- [ ] <uno>", Format::List));
    assert!(active("- [x] <uno>", Format::Task));
    assert!(active("## <t>", Format::Heading));
}

#[test]
fn a_new_link_selects_the_address_to_replace() {
    assert_eq!(format("ver <guía>", Format::Link), "ver [guía](<url>)");
    assert!(active("[<guía>](https://a.com)", Format::Link));
}

#[test]
fn list_shortcut_on_any_layout() {
    assert!(is_list_shortcut("7", true, true, false));
    assert!(is_list_shortcut("&", true, false, false));
    assert!(is_list_shortcut("/", true, false, false));
    assert!(!is_list_shortcut("7", true, false, false));
    assert!(!is_list_shortcut("/", false, false, false));
}

fn slash(marked: &str, command: Command) -> String {
    let (text, caret) = parse(marked);
    let slash = text[..caret.start].rfind('/').unwrap();
    let edit = slash_edit(&text, slash, caret.start, command, "2026-12-24").unwrap();
    show(&text, &edit)
}

#[test]
fn slash_commands_at_the_start_of_a_line() {
    assert_eq!(slash("/tar^", Command::Task), "- [ ] ^");
    assert_eq!(slash("á\n/^", Command::Heading2), "á\n## ^");
    assert_eq!(slash("/co^", Command::Code), "```\n^\n```");
    assert_eq!(slash("a\n/^", Command::Separator), "a\n\n---^");
    assert_eq!(slash("/fecha^", Command::Today), "2026-12-24^");
    assert_eq!(slash("/^", Command::NoteLink), "[[^]]");
    let table = slash("a\n/tabla^", Command::Table);
    assert!(
        table.starts_with("a\n\n| ^Col 1 | Col 2 |\n| ----- |"),
        "{table}"
    );
}

#[test]
fn slash_commands_in_the_middle_of_a_line() {
    assert_eq!(slash("leche 🥛 /tar^", Command::Task), "- [ ] leche 🥛^");
    assert_eq!(slash("- leche /tar^", Command::Task), "- [ ] leche^");
    assert_eq!(slash("- [ ] leche /tar^", Command::Task), "- [ ] leche^");
    assert_eq!(slash("hoy es /fe^.", Command::Today), "hoy es 2026-12-24^.");
    assert_eq!(slash("así: /cod^", Command::Code), "así:\n```\n^\n```");
    let table = slash("datos /tabla^", Command::Table);
    assert!(table.starts_with("datos\n\n| ^Col 1"), "{table}");
}

#[test]
fn checkboxes_and_links_under_the_pointer() {
    let text = "- [ ] ñ\n- normal";
    assert_eq!(checkbox_at(text, 0), Some(2..5));
    assert_eq!(checkbox_at(text, 3), Some(2..5));
    assert_eq!(checkbox_at(text, 8), None);
    assert_eq!(checkbox_at(text, text.len()), None);
    assert_eq!(checkbox_at("```\n- [ ] a", 6), None);

    let text = "é [[Nota]] y [web](https://a.com) https://b.com/x. `[[no]]`";
    let link = |needle: &str| link_at(text, text.find(needle).unwrap()).map(|l| l.1);
    assert_eq!(link("Nota"), Some(Link::Note("Nota".into())));
    assert_eq!(link("web"), Some(Link::Web("https://a.com".into())));
    assert_eq!(link("b.com"), Some(Link::Web("https://b.com/x".into())));
    assert_eq!(link("no]]"), None);
    assert_eq!(link(" y "), None);
}

#[test]
fn enter_continues_lists_but_not_code_or_before_the_marker() {
    let enter = |marked: &str| {
        let (text, caret) = parse(marked);
        enter_edit(&text, caret.start).map(|e| show(&text, &e))
    };
    assert_eq!(enter("- [x] ñ🦜^"), Some("- [x] ñ🦜\n- [ ] ^".into()));
    assert_eq!(enter("2. a^"), Some("2. a\n3. ^".into()));
    assert_eq!(enter("- [ ] ^"), Some("^".into()));
    assert_eq!(enter("^- a"), None);
    assert_eq!(enter("```\n- a^"), None);
    assert_eq!(enter("texto^"), None);
}

const TABLE: &str = "| A | B |\n| --- | --- |\n| 1 |   |";

#[test]
fn tables_are_found_and_walked() {
    let text = format!("x\n\n{TABLE}\n\ny");
    assert_eq!(table_at(&text, 3), Some(3..3 + TABLE.len()));
    assert_eq!(table_at(&text, 0), None);
    assert_eq!(table_at("```\n| a |\n```", 6), None);
    let from = TABLE.find('1').unwrap();
    let edit = tab_in_table(TABLE, from, false).unwrap();
    assert_eq!(edit.selection.start, TABLE.rfind("|   |").unwrap() + 2);
}

#[test]
fn enter_adds_a_row_and_leaves_from_an_empty_one() {
    let (text, caret) = parse("| A |\n| --- |\n| 1^ |");
    let edit = enter_in_table(&text, caret.start).unwrap();
    assert_eq!(apply(&text, &edit).lines().count(), 4);
    let (text, caret) = parse("| A |\n| --- |\n| 1 |\n| ^  |");
    let edit = enter_in_table(&text, caret.start).unwrap();
    assert_eq!(show(&text, &edit), "| A   |\n| --- |\n| 1   |\n\n^");
    assert_eq!(enter_in_table("| A |\n| --- |", 0), None);
}

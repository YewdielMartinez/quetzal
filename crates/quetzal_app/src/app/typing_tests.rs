//! The writing helps in the real window (GPUI's headless test platform): real keys, real
//! clicks and real undo, on a temporary vault.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    px, ClipboardItem, Entity, EntityInputHandler as _, Modifiers, TestAppContext,
    VisualTestContext,
};

use super::super::*;
use super::TableAction;
use crate::bridge::Bridge;
use crate::format_ops::Format;

struct Rig<'a> {
    app: Entity<QuetzalApp>,
    cx: &'a mut VisualTestContext,
    vault: PathBuf,
    _dir: tempfile::TempDir,
}

/// Runs the app until `done`; the vault works on its own thread.
fn until(app: &Entity<QuetzalApp>, cx: &mut VisualTestContext, done: impl Fn(&QuetzalApp) -> bool) {
    for _ in 0..500 {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| done(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn open<'a>(cx: &'a mut TestAppContext, files: &[(&str, &str)]) -> Rig<'a> {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    for (name, body) in files {
        let path = vault.join(format!("{name}.md"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    cx.update(|cx| {
        mk_ui::init(cx);
        bind_keys(cx);
    });
    let boot = Boot {
        data_dir: dir.path().join("data"),
        vault_dir: vault.clone(),
        auto_mount: false,
        custom_vault: false,
        custom_data_dir: false,
        settings: Settings::default(),
        warning: None,
        open_settings: None,
        open_graph: None,
        open_completion: false,
        link: LinkBoot {
            listening: None,
            bridge: Bridge::new(Some(dir.path())),
            uri: None,
        },
    };
    let (app, cx) = cx.add_window_view(|window, cx| QuetzalApp::new(boot, window, cx));
    until(&app, cx, |app| app.service.is_some());
    Rig {
        app,
        cx,
        vault,
        _dir: dir,
    }
}

impl Rig<'_> {
    fn note(&mut self, name: &str) {
        self.app.update_in(self.cx, |app, window, cx| {
            let id = app.service.as_ref().unwrap().read().resolve_link(name);
            app.open_note(&id.unwrap(), window, cx);
        });
        self.cx.run_until_parked();
    }

    fn editor(&mut self) -> Entity<mk_ui::TextField> {
        self.app
            .read_with(self.cx, |app, _| app.tabs.active().unwrap().editor.clone())
    }

    fn text(&mut self) -> String {
        let editor = self.editor();
        editor.read_with(self.cx, |f, _| f.text().to_string())
    }

    fn selected(&mut self) -> String {
        let editor = self.editor();
        editor.read_with(self.cx, |f, _| f.text()[f.selection()].to_string())
    }

    /// Text with the caret shown as `^`.
    fn marked(&mut self) -> String {
        let editor = self.editor();
        editor.read_with(self.cx, |f, _| {
            let mut text = f.text().to_string();
            text.insert(f.caret(), '^');
            text
        })
    }

    /// Replaces the note with `marked`: `^` is the caret, `<` `>` a selection.
    fn set(&mut self, marked: &str) {
        let editor = self.editor();
        let (mut text, mut selection) = (marked.to_string(), None);
        if let (Some(a), Some(b)) = (marked.find('<'), marked.rfind('>')) {
            text.remove(b);
            text.remove(a);
            selection = Some(a..b - 1);
        }
        let caret = text.find('^');
        text = text.replacen('^', "", 1);
        editor.update(self.cx, |field, cx| {
            field.set_text(&text, cx);
            match selection {
                Some(range) => field.set_selection(range, cx),
                None => field.set_caret(caret.unwrap_or(text.len()), cx),
            }
        });
        self.cx.run_until_parked();
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// Checks that the last change was one step: Ctrl+Z gives `before`, Ctrl+Y gives it back.
    fn one_step_back_to(&mut self, before: &str) {
        let after = self.text();
        self.keys("ctrl-z");
        assert_eq!(self.text(), before, "after undo of {after:?}");
        self.keys("ctrl-y");
        assert_eq!(self.text(), after, "after redo");
    }

    fn rows(&mut self) -> Vec<String> {
        self.app.read_with(self.cx, |app, _| {
            app.completion.as_ref().map_or_else(Vec::new, |c| {
                c.hits
                    .iter()
                    .map(|(i, _)| c.items[*i].label.clone())
                    .collect()
            })
        })
    }

    /// Clicks the middle of the bytes `from..to` of the editor.
    fn click(&mut self, needle: &str, modifiers: Modifiers) {
        let editor = self.editor();
        let at = editor.read_with(self.cx, |f, _| {
            let from = f.text().find(needle).unwrap();
            let a = f.offset_bounds(from).unwrap();
            let b = f.offset_bounds(from + needle.len()).unwrap();
            gpui::point((a.left() + b.left()) / 2.0, a.top() + px(4.0))
        });
        self.cx.simulate_click(at, modifiers);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn pairs_close_type_over_and_undo_in_one_step(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", ""), ("Beta", "")]);
    w.note("Nota");
    w.set("año 🦜 ^");
    w.input("(");
    assert_eq!(w.marked(), "año 🦜 (^)");
    w.one_step_back_to("año 🦜 ");
    w.input("x)");
    assert_eq!(w.marked(), "año 🦜 (x)^");

    w.set("");
    w.input("**");
    assert_eq!(w.marked(), "**^**");
    w.input("fin**");
    assert_eq!(w.marked(), "**fin**^");

    w.set("");
    w.input("`");
    assert_eq!(w.marked(), "`^`");
    w.keys("backspace");
    assert_eq!(w.text(), "");
    w.one_step_back_to("``");

    // Wrapping keeps the words selected, and one undo gives them back as they were.
    w.set("di <niño 🦜> ya");
    w.input("[");
    assert_eq!(w.text(), "di [niño 🦜] ya");
    assert_eq!(w.selected(), "niño 🦜");
    w.one_step_back_to("di <niño 🦜> ya".replace(['<', '>'], "").as_str());

    // `[[` opens the note list and never leaves a stray bracket.
    w.set("");
    w.input("[[");
    assert_eq!(w.marked(), "[[^]]");
    assert_eq!(w.rows(), ["Beta"]);
    w.keys("enter");
    assert_eq!(w.marked(), "[[Beta]]^");
    w.set("");
    w.input("[[Beta]]");
    assert_eq!(w.text(), "[[Beta]]");
}

#[gpui::test]
fn composing_never_pairs(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.set("");
    let editor = w.editor();
    w.cx.update(|window, cx| {
        editor.update(cx, |field, cx| {
            // A dead key, then what the system composes from it.
            field.replace_and_mark_text_in_range(None, "`", None, window, cx);
            field.replace_text_in_range(None, "`", window, cx);
        });
    });
    w.cx.run_until_parked();
    assert_eq!(w.text(), "`");
    w.cx.update(|window, cx| {
        editor.update(cx, |field, cx| {
            field.replace_and_mark_text_in_range(None, "(", None, window, cx);
        });
    });
    w.cx.run_until_parked();
    assert_eq!(w.text(), "`(");
}

#[gpui::test]
fn lists_continue_indent_and_end(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.set("- [ ] café ☕^");
    w.keys("enter");
    assert_eq!(w.marked(), "- [ ] café ☕\n- [ ] ^");
    w.one_step_back_to("- [ ] café ☕");
    w.keys("enter");
    assert_eq!(w.text(), "- [ ] café ☕\n");
    w.one_step_back_to("- [ ] café ☕\n- [ ] ");

    w.set("- á\n- b^");
    w.keys("tab");
    assert_eq!(w.text(), "- á\n  - b");
    w.one_step_back_to("- á\n- b");
    w.keys("shift-tab");
    assert_eq!(w.text(), "- á\n- b");
    w.one_step_back_to("- á\n  - b");

    // Plain text: Enter is Enter.
    w.set("hola^");
    w.keys("enter");
    assert_eq!(w.text(), "hola\n");
}

#[gpui::test]
fn a_pasted_address_links_the_selection(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.cx.write_to_clipboard(ClipboardItem::new_string("https://example.com".into()));
    w.set("ver <la guía 🦜>");
    w.keys("ctrl-v");
    assert_eq!(w.text(), "ver [la guía 🦜](https://example.com)");
    w.one_step_back_to("ver la guía 🦜");
    // Without a selection it is a plain paste.
    w.set("^");
    w.keys("ctrl-v");
    assert_eq!(w.text(), "https://example.com");
}

#[gpui::test]
fn shortcuts_format_and_leave_the_app_ones_without_a_selection(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.set("é <árbol>");
    w.keys("ctrl-i");
    assert_eq!(w.text(), "é *árbol*");
    assert_eq!(w.selected(), "árbol");
    w.one_step_back_to("é árbol");

    w.set("é <árbol>");
    w.keys("ctrl-b");
    assert_eq!(w.text(), "é **árbol**");
    w.set("é <árbol>");
    w.keys("ctrl-k");
    assert_eq!(w.text(), "é [árbol](url)");
    assert_eq!(w.selected(), "url");

    w.set("uno^");
    w.keys("ctrl-shift-7");
    assert_eq!(w.text(), "- uno");
    w.one_step_back_to("uno");

    w.set("dos^");
    let sidebar = w.app.read_with(w.cx, |app, _| app.sidebar_open);
    w.keys("ctrl-b");
    assert_eq!(w.text(), "dos");
    assert_ne!(w.app.read_with(w.cx, |app, _| app.sidebar_open), sidebar);
    w.keys("ctrl-k");
    assert!(w.app.read_with(w.cx, |app, _| app.palette.is_some()));
}

/// The two switches of the panels: vault, information.
fn switches(w: &mut Rig) -> (bool, bool) {
    w.app
        .read_with(w.cx, |app, _| (app.sidebar_open, app.inspector_open))
}

#[gpui::test]
fn ctrl_b_is_bold_with_a_selection_and_the_panels_without_one(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.cx.simulate_resize(gpui::size(px(1200.0), px(800.0)));
    w.note("Nota");
    let start = switches(&mut w);
    w.set("uno <dos>");
    w.keys("ctrl-b");
    assert_eq!(w.text(), "uno **dos**");
    assert_eq!(switches(&mut w), start, "with a selection the panels stay");
    w.set("uno^");
    w.keys("ctrl-b");
    assert_eq!(switches(&mut w), (!start.0, start.1));
    w.keys("ctrl-alt-b");
    assert_eq!(switches(&mut w), (!start.0, !start.1));
}

#[gpui::test]
fn focus_mode_hides_both_panels_and_saves_the_switches_from_before(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    std::fs::create_dir_all(w._dir.path().join("data")).unwrap();
    w.cx.simulate_resize(gpui::size(px(1200.0), px(800.0)));
    w.note("Nota");
    w.app.update_in(w.cx, |app, _, _| {
        app.sidebar_open = true;
        app.inspector_open = false;
    });
    w.keys("ctrl-shift-e");
    assert_eq!(switches(&mut w), (false, false));
    let saved = settings::load(&w._dir.path().join("data")).0;
    assert_eq!((saved.sidebar_open, saved.inspector_open), (true, false));
    w.keys("ctrl-shift-e");
    assert_eq!(switches(&mut w), (true, false));
    // A panel toggled by hand ends focus mode and keeps what it shows.
    w.keys("ctrl-shift-e");
    w.keys("ctrl-b");
    assert_eq!(switches(&mut w), (true, false));
    w.keys("ctrl-shift-e");
    assert_eq!(switches(&mut w), (false, false));
}

#[gpui::test]
fn the_format_bar_applies_without_taking_the_focus(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.set("uno <dos> tres");
    let placed = w.app.read_with(w.cx, |app, _| app.typing.placed.is_some());
    assert!(placed, "the bar is placed over a selection");
    w.app.update(w.cx, |app, cx| {
        app.format_selection(Format::Task, cx);
    });
    w.cx.run_until_parked();
    assert_eq!(w.text(), "- [ ] uno dos tres");
    assert_eq!(w.selected(), "dos");
    w.one_step_back_to("uno dos tres");
}

#[gpui::test]
fn a_click_toggles_the_box_and_ctrl_click_opens_the_link(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", ""), ("Otra", "")]);
    w.note("Nota");
    w.set("é\n- [ ] señal 🦜\nver [[Otra]]^");
    w.click("[ ]", Modifiers::default());
    assert_eq!(w.text(), "é\n- [x] señal 🦜\nver [[Otra]]");
    w.one_step_back_to("é\n- [ ] señal 🦜\nver [[Otra]]");
    w.click("[x]", Modifiers::default());
    assert_eq!(w.text(), "é\n- [ ] señal 🦜\nver [[Otra]]");
    // A click on the words leaves the box alone.
    w.click("señal", Modifiers::default());
    assert_eq!(w.text(), "é\n- [ ] señal 🦜\nver [[Otra]]");

    w.click("Otra", Modifiers::control());
    let title = w
        .app
        .read_with(w.cx, |app, _| app.tabs.active().unwrap().title.clone());
    assert_eq!(title, "Otra");
}

#[gpui::test]
fn the_slash_menu_inserts_in_one_step(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.set("");
    w.input("/");
    assert_eq!(w.rows().len(), 13);
    w.input("tar");
    assert_eq!(w.rows(), ["Tarea"]);
    w.keys("enter");
    assert_eq!(w.text(), "- [ ] ");
    w.one_step_back_to("/tar");

    w.set("leche 🥛 ^");
    w.input("/tab");
    assert_eq!(w.rows(), ["Tabla"]);
    w.keys("tab");
    assert!(w.text().starts_with("leche 🥛\n\n| Col 1 | Col 2 |"));
    w.one_step_back_to("leche 🥛 /tab");

    // Not inside code, not in a path.
    w.set("`a ^");
    w.input("/");
    assert!(w.rows().is_empty());
    w.set("y^");
    w.input("/o");
    assert!(w.rows().is_empty());

    // Switched off: the text stays as typed.
    w.app.update(w.cx, |app, _| {
        app.settings.editor.helps.slash_menu = false;
    });
    w.set("");
    w.input("/");
    assert!(w.rows().is_empty());
}

#[gpui::test]
fn templates_bring_front_matter_only_to_an_empty_note(cx: &mut TestAppContext) {
    let mine = "---\ntags: [mia]\n---\n# {{titulo}} {{nada}}\n";
    let mut w = open(
        cx,
        &[
            ("Vacía", ""),
            ("Llena", "ya hay texto\n\n"),
            ("Plantillas/Reunion", mine),
        ],
    );
    w.note("Vacía");
    w.set("");
    w.input("/pla");
    assert_eq!(w.rows(), ["Plantilla"]);
    w.keys("enter");
    assert_eq!(w.text(), "/plantilla ");
    // The vault's file replaces the built-in one of the same name.
    assert_eq!(w.rows()[0], "Bug");
    w.input("reu");
    assert_eq!(w.rows(), ["Reunion"]);
    w.keys("enter");
    assert_eq!(w.text(), "# Vacía {{nada}}\n");
    w.one_step_back_to("/plantilla reu");
    let file = w.vault.join("Vacía.md");
    until(&w.app, w.cx, |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t.starts_with("---\ntags: [mia]\n---\n"))
    });
    w.cx.run_until_parked();
    // The block is not in the editor, and writing it did not reset the undo history.
    assert_eq!(w.text(), "# Vacía {{nada}}\n");
    w.keys("ctrl-z");
    assert_eq!(w.text(), "/plantilla reu");

    w.note("Llena");
    w.set("ya hay texto\n\n^");
    w.input("/plantilla diario");
    w.keys("enter");
    assert!(w.text().starts_with("ya hay texto\n\n# "), "{}", w.text());
    assert!(!w.text().contains("tags:"));
    w.one_step_back_to("ya hay texto\n\n/plantilla diario");
}

#[gpui::test]
fn a_new_note_can_start_from_a_template(cx: &mut TestAppContext) {
    let mut w = open(cx, &[]);
    assert!(!w.vault.join("Plantillas").exists());
    w.app.update_in(w.cx, |app, window, cx| {
        app.ask_new_note(None, window, cx);
        // "Plan" is the third built-in.
        app.choose_template(Some(2), cx);
    });
    w.cx.run_until_parked();
    w.input("Mudanza 📦");
    let typed = w.app.read_with(w.cx, |app, cx| match &app.dialog {
        Some(Dialog::NewNote { field, .. }) => field.read(cx).text().to_string(),
        _ => "no dialog".to_string(),
    });
    assert_eq!(typed, "Mudanza 📦");
    w.app
        .update_in(w.cx, |app, window, cx| app.confirm_dialog(window, cx));
    until(&w.app, w.cx, |app| app.tabs.active().is_some());
    assert!(
        w.text().starts_with("# Mudanza 📦\n\nFecha: 2"),
        "{}",
        w.text()
    );
    let written = std::fs::read_to_string(w.vault.join("Mudanza 📦.md")).unwrap();
    assert!(
        written.starts_with("---\ntype: plan\nstatus: draft\n---\n# Mudanza"),
        "{written}"
    );
    assert!(
        !w.vault.join("Plantillas").exists(),
        "nothing else is written"
    );
}

#[gpui::test]
fn tables_move_grow_and_align_on_leaving(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    let table = "| Año | B |\n| --- | --- |\n| 1 | 2 |";
    w.set(&format!("{table}\n\nfin").replacen("Año", "Año^", 1));
    w.keys("tab");
    assert_eq!(w.marked(), format!("{table}\n\nfin").replacen("B", "^B", 1));
    w.keys("shift-tab");

    w.app
        .update(w.cx, |app, cx| app.table_action(TableAction::AddColumn, cx));
    w.cx.run_until_parked();
    assert!(w.text().starts_with("| Año |     | B   |"), "{}", w.text());
    w.one_step_back_to(&format!("{table}\n\nfin"));
    w.app.update(w.cx, |app, cx| {
        app.table_action(TableAction::RemoveColumn, cx)
    });
    w.cx.run_until_parked();

    // Typing inside and then leaving aligns, as its own step.
    w.set(&format!("{table}^\n\nfin"));
    w.keys("left left");
    w.input("🦜 largo");
    let before = w.text();
    w.keys("ctrl-end");
    let aligned = "| Año | B        |\n| --- | -------- |\n| 1   | 2🦜 largo |\n\nfin";
    assert_eq!(w.text(), aligned);
    assert_ne!(w.text(), before, "aligned on leaving");
    assert!(w.marked().ends_with("fin^"), "{}", w.marked());
    w.one_step_back_to(&before);

    w.set("| A |\n| --- |\n| 1^ |");
    w.keys("enter");
    assert_eq!(w.text().lines().count(), 4);
    w.keys("enter");
    assert_eq!(w.text(), "| A   |\n| --- |\n| 1   |\n\n");
}

#[gpui::test]
fn switched_off_helps_do_nothing(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", ""), ("Beta", "")]);
    w.note("Nota");
    w.app.update(w.cx, |app, _| {
        let helps = &mut app.settings.editor.helps;
        helps.continue_lists = false;
        helps.auto_close = false;
        helps.paste_url = false;
        helps.format_bar = false;
        helps.autocomplete = false;
    });
    w.set("- a^");
    w.keys("enter");
    assert_eq!(w.text(), "- a\n");
    w.set("");
    w.input("(");
    assert_eq!(w.text(), "(");
    w.cx.write_to_clipboard(ClipboardItem::new_string("https://example.com".into()));
    w.set("<x>");
    w.keys("ctrl-v");
    assert_eq!(w.text(), "https://example.com");
    w.set("");
    w.input("[[");
    assert!(w.rows().is_empty());
}

#[gpui::test]
fn the_help_sheet_opens_and_escape_closes_it(cx: &mut TestAppContext) {
    let mut w = open(cx, &[("Nota", "")]);
    w.note("Nota");
    w.app
        .update_in(w.cx, |app, window, cx| app.open_help(window, cx));
    w.cx.run_until_parked();
    assert!(w.app.read_with(w.cx, |app, _| app.typing.help.is_some()));
    w.keys("escape");
    assert!(w.app.read_with(w.cx, |app, _| app.typing.help.is_none()));
    w.input("a");
    assert_eq!(w.text(), "a", "the editor has the focus again");
}

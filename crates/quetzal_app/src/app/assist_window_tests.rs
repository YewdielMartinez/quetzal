//! The autocomplete and the styling in the real window (GPUI's headless test platform), with a
//! temporary vault.

use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::super::*;
use crate::bridge::Bridge;

/// The index is read on its own thread.
fn settle(app: &Entity<QuetzalApp>, cx: &mut VisualTestContext) {
    for _ in 0..500 {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| app.service.is_some()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the vault did not open");
}

fn text(app: &Entity<QuetzalApp>, cx: &mut VisualTestContext) -> String {
    app.read_with(cx, |app, cx| {
        app.tabs
            .active()
            .unwrap()
            .editor
            .read(cx)
            .text()
            .to_string()
    })
}

/// The labels of the popup rows.
fn rows(app: &Entity<QuetzalApp>, cx: &mut VisualTestContext) -> Vec<String> {
    app.read_with(cx, |app, _| {
        app.completion.as_ref().map_or_else(Vec::new, |c| {
            c.hits
                .iter()
                .map(|(i, _)| c.items[*i].label.clone())
                .collect()
        })
    })
}

#[gpui::test]
fn typing_opens_filters_accepts_and_dismisses(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    for (name, body) in [("Alfa", "#casa"), ("Beta", "#campo"), ("Zeta", "")] {
        std::fs::write(vault.join(format!("{name}.md")), body).unwrap();
    }
    cx.update(|cx| {
        mk_ui::init(cx);
        bind_keys(cx);
    });
    let boot = Boot {
        data_dir: dir.path().join("data"),
        vault_dir: vault,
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
    settle(&app, cx);
    app.update_in(cx, |app, window, cx| {
        let id = app.service.as_ref().unwrap().read().resolve_link("Zeta");
        app.open_note(&id.unwrap(), window, cx);
    });
    cx.run_until_parked();

    cx.simulate_input("[[");
    assert_eq!(rows(&app, cx), ["Alfa", "Beta"]);
    let anchored = app.read_with(cx, |app, cx| {
        let c = app.completion.as_ref().unwrap();
        c.editor.read(cx).offset_bounds(c.trigger.start).is_some()
    });
    assert!(anchored);
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&app, cx), "[[Beta]]");
    assert!(rows(&app, cx).is_empty());

    cx.simulate_input(" #ca");
    assert_eq!(rows(&app, cx), ["campo", "casa"]);
    cx.simulate_keystrokes("tab");
    assert_eq!(text(&app, cx), "[[Beta]] #campo");
    assert!(rows(&app, cx).is_empty());

    cx.simulate_input(" [[al");
    assert_eq!(rows(&app, cx), ["Alfa"]);
    cx.simulate_keystrokes("escape");
    assert!(rows(&app, cx).is_empty());
    // Still dismissed while the same token grows; Enter is a newline again.
    cx.simulate_input("f");
    assert!(rows(&app, cx).is_empty());
    cx.simulate_keystrokes("enter");
    // The brackets were closed for the user, so the line breaks between them.
    assert_eq!(text(&app, cx), "[[Beta]] #campo [[alf\n]]");

    cx.simulate_keystrokes("ctrl-end enter");
    cx.simulate_input("**b** [[");
    assert!(!rows(&app, cx).is_empty());
    cx.simulate_keystrokes("left left");
    assert!(rows(&app, cx).is_empty(), "the caret left the token");

    let styled = app.read_with(cx, |app, cx| {
        let editor = app.tabs.active().unwrap().editor.read(cx);
        editor.highlights().iter().any(|(_, h)| h.bold)
    });
    assert!(styled);
}

use super::*;

#[test]
fn round_trip_and_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load(dir.path()), (Settings::default(), None));
    let settings = Settings {
        vault: Some("v".into()),
        folders: vec![Folder {
            path: "f".into(),
            read_only: true,
        }],
        open_tabs: vec!["a.md".into()],
        active_tab: Some("a.md".into()),
        collapsed: vec!["x|".into()],
        theme: "light".into(),
        palette: "nord".into(),
        accent: "#FF9AA2".into(),
        density: Density::Compact,
        motion: Motion::Reduced,
        icon_style: IconStyle::Stroke,
        editor: EditorPrefs {
            font: "Consolas".into(),
            wrap: false,
            line_numbers: true,
            default_view: View::Split,
            ..EditorPrefs::default()
        },
        auto_mount_dronte: false,
        new_note_folder: "a/b".into(),
        graph: GraphPrefs {
            tags: true,
            repulsion: 400,
            ..GraphPrefs::default()
        },
        ..Settings::default()
    };
    save(dir.path(), &settings).unwrap();
    save(dir.path(), &settings).unwrap();
    assert_eq!(load(dir.path()), (settings, None));
}

#[test]
fn partial_file_takes_defaults_and_damaged_file_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(FILE), r#"{"theme":"oled","new":1}"#).unwrap();
    assert_eq!(load(dir.path()).0.theme, "oled");
    std::fs::write(dir.path().join(FILE), "{nope").unwrap();
    let (settings, warning) = load(dir.path());
    assert_eq!(settings, Settings::default());
    assert!(warning.is_some());
    assert!(dir.path().join("settings.json.bad").is_file());
}

fn parsed(text: &str) -> Settings {
    parse(text).unwrap()
}

#[test]
fn exports_are_light_until_dark_is_chosen() {
    assert!(!parsed("{}").export_dark);
    assert!(!parsed(r#"{"export_dark":"oscuro"}"#).export_dark);
    assert!(parsed(r#"{"export_dark":true}"#).export_dark);
}

#[test]
fn icon_style_is_written_as_pixel_or_stroke() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::default();
    assert_eq!(settings.icon_style, IconStyle::Pixel);
    save(dir.path(), &settings).unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(text.contains(r#""icon_style": "pixel""#), "{text}");
    settings.icon_style = IconStyle::Stroke;
    save(dir.path(), &settings).unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(text.contains(r#""icon_style": "stroke""#), "{text}");
    assert_eq!(load(dir.path()).0.icon_style, IconStyle::Stroke);
}

#[test]
fn unknown_icon_style_falls_back_and_keeps_the_rest() {
    let unknown = parsed(r#"{"icon_style":"neon","theme":"oled","motion":"reduced"}"#);
    assert_eq!(unknown.icon_style, IconStyle::Pixel);
    assert_eq!(unknown.theme, "oled");
    assert_eq!(unknown.motion, Motion::Reduced);
    let wrong_type = parsed(r#"{"icon_style":3,"theme":"light"}"#);
    assert_eq!(wrong_type.icon_style, IconStyle::Pixel);
    assert_eq!(wrong_type.theme, "light");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(FILE),
        r##"{"icon_style":"Stroke ","accent":"#FF9AA2"}"##,
    )
    .unwrap();
    let (settings, warning) = load(dir.path());
    assert_eq!(settings.icon_style, IconStyle::Pixel);
    assert_eq!(settings.accent, "#FF9AA2");
    assert_eq!(warning, None);
}

#[test]
fn old_file_without_icon_style_is_pixel() {
    let old = parsed(r#"{"theme":"dark","editor":{"font_size":16}}"#);
    assert_eq!(old.icon_style, IconStyle::Pixel);
    assert_eq!(old.editor.font_size, 16);
}

#[test]
fn old_files_migrate_and_bad_values_reset_only_themselves() {
    let old = parsed(r#"{"theme":"oled","preview":true,"folders":[{"path":"f"}]}"#);
    assert_eq!(old.editor.default_view, View::Preview);
    assert_eq!(old.folders.len(), 1);
    assert!(old.auto_mount_selachi && old.ecosystem.highlight_memory);
    let newer = parsed(r#"{"theme":"light","motion":"warp","density":3,"graph":[1]}"#);
    assert_eq!(newer.theme, "light");
    assert_eq!(newer.motion, Motion::System);
    assert_eq!(newer.density, Density::Normal);
    assert_eq!(newer.graph, GraphPrefs::default());
    let partial = parsed(r#"{"editor":{"font_size":99,"default_view":"x","wrap":false}}"#);
    assert_eq!(partial.editor.font_size, FONT_SIZE.1);
    assert_eq!(partial.editor.default_view, View::Edit);
    assert!(!partial.editor.wrap);
    assert_eq!(partial.editor.autosave_ms, 800);
    assert_eq!(parsed(r#"{"new_note_folder":"../x"}"#).new_note_folder, "");
    assert_eq!(
        parsed(r#"{"daily_format":"a:b"}"#).daily_format,
        DAILY_FORMAT
    );
}

#[test]
fn names_and_layout() {
    let day = (2026, 3, 7);
    assert_eq!(daily_name("YYYY-MM-DD", day), Some("2026-03-07".into()));
    assert_eq!(
        daily_name("diario\\DD.MM.YY", day),
        Some("diario/07.03.26".into())
    );
    assert_eq!(daily_name("..", day), None);
    assert_eq!(daily_name("  ", day), None);
    assert_eq!(folder_name("C:\\x"), None);
    assert_eq!(folder_name("/x"), None);
    assert_eq!(folder_name("Inbox/"), Some("Inbox".into()));
    let (ours, theirs) = (
        GraphPrefs::default().layout_config(),
        LayoutConfig::default(),
    );
    assert_eq!(ours.charge, theirs.charge);
    assert_eq!(ours.link_distance, theirs.link_distance);
}

#[test]
fn frame_and_tree_prefs_default_persist_and_tolerate_bad_values() {
    let old = parsed(r#"{"theme":"light"}"#);
    assert_eq!(old.frame, FrameStyle::Panels);
    assert!(!old.show_task_files);
    let bad = parsed(r#"{"frame":"glass","show_task_files":"yes","theme":"oled"}"#);
    assert_eq!(bad.frame, FrameStyle::Panels);
    assert!(!bad.show_task_files);
    assert_eq!(bad.theme, "oled");
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        frame: FrameStyle::Flat,
        show_task_files: true,
        ..Settings::default()
    };
    save(dir.path(), &settings).unwrap();
    let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(text.contains(r#""frame": "flat""#), "{text}");
    assert_eq!(load(dir.path()), (settings, None));
}

#[test]
fn the_diary_has_its_defaults_and_cleans_its_folder() {
    let old = parsed(r#"{"theme":"oled"}"#);
    assert_eq!(old.journal_folder, "Diario");
    assert!(old.journal_agents && !old.open_today);
    let set =
        parsed(r#"{"journal_folder":"Notas\\Dias/","journal_agents":false,"open_today":true}"#);
    assert_eq!(set.journal_folder, "Notas/Dias");
    assert!(!set.journal_agents && set.open_today);
    for bad in [r#""../x""#, r#""C:\\x""#, r#""""#, "3"] {
        let settings = parsed(&format!(r#"{{"journal_folder":{bad},"theme":"light"}}"#));
        assert_eq!(settings.journal_folder, "Diario", "{bad}");
        assert_eq!(settings.theme, "light");
    }
    let odd = parsed(r#"{"journal_agents":"no","open_today":1}"#);
    assert!(odd.journal_agents && !odd.open_today);
}

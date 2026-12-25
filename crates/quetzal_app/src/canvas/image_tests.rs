//! Pictures on a board in the real window: pasted, dropped, undone, damaged and saved.

use std::path::PathBuf;

use eco_canvas::{Kind, Scene, MAX_IMAGE_BYTES};
use gpui::{ClipboardItem, Image, ImageFormat, TestAppContext};

use super::CanvasView;
use crate::app::{Dialog, SetExport};
use crate::tasks::window_tests::{open, Rig};

pub(super) fn png(w: u32, h: u32, shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let pixels = image::RgbaImage::from_pixel(w, h, image::Rgba([shade, 80, 40, 255]));
    image::DynamicImage::ImageRgba8(pixels)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

impl Rig<'_> {
    pub(super) fn empty_board(&mut self) -> PathBuf {
        let path = self.vault.join("Pizarras/Fotos.excalidraw");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, Scene::new().to_json()).unwrap();
        self.open_board("Pizarras/Fotos.excalidraw");
        path
    }

    fn drop_on_board(&mut self, paths: Vec<PathBuf>) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.canvas.view.update(cx, |view, cx| {
                view.drop_files(paths, [0.0, 0.0], window, cx);
            });
        });
        self.cx.run_until_parked();
    }

    fn board_view<R>(&mut self, f: impl FnOnce(&CanvasView) -> R) -> R {
        self.app
            .read_with(self.cx, |app, cx| f(app.canvas.view.read(cx)))
    }

    fn pictures_on_board(&mut self) -> usize {
        self.board_view(|view| {
            view.editor().map_or(0, |e| {
                e.scene()
                    .elements()
                    .iter()
                    .filter(|e| matches!(e.kind, Kind::Image(_)))
                    .count()
            })
        })
    }

    fn said(&mut self) -> String {
        self.app
            .read_with(self.cx, |app, _| app.notice.clone().unwrap_or_default())
    }
}

#[gpui::test]
fn dropped_pictures_go_side_by_side_as_one_step_and_are_saved(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    let path = rig.empty_board();
    let files: Vec<PathBuf> = (0..3_u8)
        .map(|i| {
            let file = rig.vault.join(format!("foto{i}.png"));
            std::fs::write(&file, png(40, 30, i * 60)).unwrap();
            file
        })
        .collect();
    rig.drop_on_board(files);
    assert_eq!(rig.pictures_on_board(), 3);
    assert_eq!(rig.board_view(|v| v.selection().len()), 3);
    // Decoded off the thread and kept.
    assert!(!rig.board_view(CanvasView::busy_with_pictures));
    assert!(rig.board_view(|v| v.pictures.held()) > 0);
    let xs: Vec<f64> = rig.board_view(|v| {
        let scene = v.editor().unwrap().scene();
        scene.elements().iter().map(|e| e.rect.x).collect()
    });
    assert!(xs.windows(2).all(|w| w[0] + 40.0 <= w[1]), "{xs:?}");

    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| view.undo(cx));
    });
    assert_eq!(rig.pictures_on_board(), 0);
    rig.pause();
    // Nothing uses the files: they are not written, but redo still finds them.
    let saved = Scene::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(saved.unused_files().is_empty() && saved.elements().is_empty());
    assert!(!std::fs::read_to_string(&path).unwrap().contains("base64"));
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| view.redo(cx));
    });
    rig.pause();
    let saved = Scene::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.elements().len(), 3);
    assert!(std::fs::read_to_string(&path).unwrap().contains("base64"));
}

#[gpui::test]
fn a_pasted_picture_is_added_and_bad_files_are_reported(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.empty_board();
    let image = Image::from_bytes(ImageFormat::Png, png(20, 20, 9));
    rig.cx.write_to_clipboard(ClipboardItem::new_image(&image));
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.canvas
            .view
            .update(cx, |view, cx| view.paste(window, cx));
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.pictures_on_board(), 1);

    let huge = rig.vault.join("enorme.png");
    std::fs::write(&huge, vec![0; MAX_IMAGE_BYTES + 1]).unwrap();
    rig.drop_on_board(vec![huge]);
    assert_eq!(rig.pictures_on_board(), 1);
    assert!(rig.said().contains("10 MB"), "{}", rig.said());

    let text = rig.vault.join("nota.txt");
    std::fs::write(&text, "hola").unwrap();
    rig.drop_on_board(vec![text]);
    assert!(rig.said().contains("PNG, JPEG"), "{}", rig.said());

    // A good header and nothing else: it is added, and shown as not available.
    let mut bytes = png(20, 20, 9);
    bytes.truncate(40);
    let damaged = rig.vault.join("rota.png");
    std::fs::write(&damaged, bytes).unwrap();
    rig.drop_on_board(vec![damaged]);
    assert_eq!(rig.pictures_on_board(), 2);
    assert!(!rig.board_view(CanvasView::busy_with_pictures));
}

impl Rig<'_> {
    fn set_export(&mut self, set: SetExport) {
        self.app.update(self.cx, |app, cx| app.set_export(set, cx));
        self.cx.run_until_parked();
    }

    /// The proposed name, and whether the export can go ahead.
    fn exporting(&mut self) -> (String, bool) {
        self.app.read_with(self.cx, |app, _| match &app.dialog {
            Some(Dialog::Export(e)) => (e.file_name(), e.sizes.is_some() && e.problem().is_none()),
            _ => panic!("no export dialog"),
        })
    }
}

#[gpui::test]
fn the_export_dialog_names_and_writes_the_picture(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.empty_board();
    rig.add("uno");
    rig.add("dos");
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            view.set_selection(vec!["uno".into()], cx);
        });
        app.ask_export(cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.exporting(), ("Fotos.png".to_string(), true));
    assert!(rig.app.read_with(rig.cx, |app, _| matches!(
        &app.dialog,
        Some(Dialog::Export(e)) if e.preview.is_some() && !e.only_selection
    )));
    rig.set_export(SetExport::Selection(true));
    rig.set_export(SetExport::Svg(true));
    assert_eq!(rig.exporting().0, "Fotos (selección).svg");

    let out = rig.vault.join("salida");
    rig.app
        .update_in(rig.cx, |app, window, cx| app.confirm_dialog(window, cx));
    rig.cx.simulate_new_path_selection(|_| Some(out.clone()));
    rig.cx.run_until_parked();
    let written = std::fs::read(rig.vault.join("salida.svg")).unwrap();
    let inside = eco_canvas::embedded_scene(&written).unwrap();
    assert!(inside.contains("\"uno\"") && !inside.contains("\"dos\""));

    rig.app
        .update_in(rig.cx, |app, window, cx| app.copy_board_image(window, cx));
    rig.cx.run_until_parked();
    let item = rig.cx.read_from_clipboard().unwrap();
    assert!(matches!(
        item.entries().first(),
        Some(gpui::ClipboardEntry::Image(i)) if i.bytes.starts_with(b"\x89PNG")
    ));
}

#[gpui::test]
fn the_colours_of_the_export_are_remembered_and_copied(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    std::fs::create_dir_all(rig.dir.path().join("data")).unwrap();
    rig.empty_board();
    rig.add("uno");
    rig.app.update(rig.cx, |app, cx| app.ask_export(cx));
    rig.cx.run_until_parked();
    let chosen = |rig: &mut Rig| {
        rig.app.read_with(rig.cx, |app, _| match &app.dialog {
            Some(Dialog::Export(e)) => e.choice().dark,
            _ => panic!("no export dialog"),
        })
    };
    let preview = |rig: &mut Rig| {
        rig.app.read_with(rig.cx, |app, _| match &app.dialog {
            Some(Dialog::Export(e)) => {
                e.preview.as_ref().unwrap().as_bytes(0).unwrap()[..4].to_vec()
            }
            _ => panic!("no export dialog"),
        })
    };
    assert!(!chosen(&mut rig));
    assert_eq!(preview(&mut rig), [255; 4]);
    rig.set_export(SetExport::Dark(true));
    assert!(chosen(&mut rig));
    assert_eq!(preview(&mut rig), [18, 18, 18, 255]);
    rig.pause();
    let data = rig.dir.path().join("data");
    assert!(crate::settings::load(&data).0.export_dark);

    rig.app.update(rig.cx, |app, cx| {
        app.dialog = None;
        app.ask_export(cx);
    });
    rig.cx.run_until_parked();
    assert!(chosen(&mut rig));

    for (dark, shade) in [(true, 18), (false, 255)] {
        rig.set_export(SetExport::Dark(dark));
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.dialog = None;
            app.copy_board_image(window, cx);
        });
        rig.cx.run_until_parked();
        let item = rig.cx.read_from_clipboard().unwrap();
        let Some(gpui::ClipboardEntry::Image(copied)) = item.entries().first() else {
            panic!("no picture");
        };
        let pixels = image::load_from_memory(&copied.bytes).unwrap().into_rgba8();
        assert_eq!(pixels.get_pixel(0, 0).0, [shade, shade, shade, 255]);
        rig.app.update(rig.cx, |app, cx| app.ask_export(cx));
        rig.cx.run_until_parked();
    }
}

#[gpui::test]
fn importing_makes_new_boards_and_reports(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    let taken = rig.empty_board();
    rig.canvases();
    let before = std::fs::read_to_string(&taken).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let source = outside.path().join("Fotos.excalidraw");
    let mut editor = eco_canvas::Editor::new(Scene::new(), 1);
    let rect = eco_canvas::Rect {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
    };
    let shape = eco_canvas::Element::new("a".into(), Kind::Rectangle, rect);
    editor.apply(eco_canvas::Command::Add(vec![shape])).unwrap();
    std::fs::write(&source, editor.into_scene().to_json()).unwrap();

    rig.app
        .update(rig.cx, |app, cx| app.import_boards(vec![source], cx));
    crate::tasks::window_tests::until(&rig.app, rig.cx, |app| app.canvas.rows.len() == 2);
    assert_eq!(std::fs::read_to_string(&taken).unwrap(), before);
    assert!(rig.vault.join("Pizarras/Fotos 2.excalidraw").exists());
    rig.app.read_with(rig.cx, |app, _| match &app.dialog {
        Some(Dialog::ImportReport(lines)) => {
            assert_eq!(lines[0], "1 pizarra importada.");
            assert_eq!(lines[1], "«Fotos 2»: 1 elemento");
        }
        _ => panic!("no report"),
    });
}

#[gpui::test]
fn a_note_draws_the_boards_it_embeds_and_follows_their_changes(cx: &mut TestAppContext) {
    use crate::app::Embed;
    use crate::tasks::window_tests::until;

    let note = "![[Mapa]]\n\n![[Mapa|400]]\n\n![[Otra]]\n\n![[Nota]]".to_string();
    let mut rig = open(cx, &[("Nota.md", String::new()), ("Vista.md", note)]);
    let path = rig.vault.join("Pizarras/Mapa.excalidraw");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let board = |w: f64| {
        let mut editor = eco_canvas::Editor::new(Scene::new(), 1);
        let rect = eco_canvas::Rect {
            x: 0.0,
            y: 0.0,
            w,
            h: w / 2.0,
        };
        let shape = eco_canvas::Element::new("a".into(), Kind::Rectangle, rect);
        editor.apply(eco_canvas::Command::Add(vec![shape])).unwrap();
        editor.into_scene().to_json()
    };
    std::fs::write(&path, board(1000.0)).unwrap();
    until(&rig.app, rig.cx, |app| {
        app.service
            .as_ref()
            .is_some_and(|s| s.read().boards().count() == 1 && s.read().notes().count() == 2)
    });
    let id = rig.app.read_with(rig.cx, |app, _| {
        let vault = app.service.as_ref().unwrap().read();
        // The embed is a link of the note.
        let board = vault.boards().next().unwrap().id.clone();
        assert_eq!(vault.board_linked_from(&board).len(), 1);
        let note = vault.notes().find(|n| n.title() == "Vista").unwrap();
        note.id.clone()
    });
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_note(&id, window, cx);
        app.set_view(crate::settings::View::Preview, cx);
    });
    until(&rig.app, rig.cx, |app| {
        app.embeds.shown.len() == 4 && app.embeds.idle()
    });
    let get = |name: &str, width| (name.to_string(), width);
    rig.app.read_with(rig.cx, |app, _| {
        let shown = &app.embeds.shown;
        assert!(matches!(shown[&get("Otra", None)], Embed::Missing));
        assert!(matches!(shown[&get("Nota", None)], Embed::Note));
        assert!(matches!(
            shown[&get("Mapa", Some(400))],
            Embed::Board { .. }
        ));
    });
    let height = |rig: &mut Rig, selector: &'static str| {
        rig.cx.run_until_parked();
        let bounds = rig.cx.debug_bounds(selector).unwrap();
        (f32::from(bounds.size.width), f32::from(bounds.size.height))
    };
    let full = height(&mut rig, "embed-0");
    let narrow = height(&mut rig, "embed-1");
    assert!(
        narrow.0 <= 414.0 && full.0 > narrow.0,
        "{full:?} {narrow:?}"
    );
    assert!(full.1 > narrow.1, "{full:?} {narrow:?}");

    // Changed by someone else: drawn again, taller than it is wide is now.
    std::fs::write(&path, board(10.0)).unwrap();
    until(&rig.app, rig.cx, |app| {
        matches!(&app.embeds.shown[&get("Mapa", None)], Embed::Board { drawing, .. }
            if drawing.borrow().bounds().is_some_and(|b| b.w == 10.0))
    });
    assert!(height(&mut rig, "embed-0").1 < full.1);
}

#[gpui::test]
fn resizing_a_picture_keeps_its_proportions_unless_shift_frees_it(cx: &mut TestAppContext) {
    use super::interact::Mods;

    let mut rig = open(cx, &[]);
    rig.empty_board();
    let file = rig.vault.join("foto.png");
    std::fs::write(&file, png(100, 50, 3)).unwrap();
    rig.drop_on_board(vec![file]);
    for (shift, ratio) in [(false, 2.0), (true, 1.0)] {
        let size = rig.app.update_in(rig.cx, |app, window, cx| {
            app.canvas.view.update(cx, |view, cx| {
                let b = view.editor().unwrap().scene().bounds().unwrap();
                let corner = [b.x + b.w, b.y + b.h];
                let mods = Mods {
                    shift,
                    ..Mods::default()
                };
                // To a square, as far as the handle is concerned.
                let to = [b.x + b.h * 4.0, b.y + b.h * 4.0];
                view.act(window, cx, |ui, editor, env| {
                    ui.down(editor, env, corner, Mods::default(), 1);
                    ui.drag(editor, env, to, mods);
                    ui.up(editor, env, to, mods);
                });
                let b = view.editor().unwrap().scene().bounds().unwrap();
                view.undo(cx);
                b
            })
        });
        assert!((size.w / size.h - ratio).abs() < 0.05, "{shift}: {size:?}");
    }
}

#[gpui::test]
fn after_an_exclamation_mark_only_boards_are_offered(cx: &mut TestAppContext) {
    use crate::tasks::window_tests::until;

    let mut rig = open(
        cx,
        &[("Nota.md", String::new()), ("Otra.md", String::new())],
    );
    rig.empty_board();
    until(&rig.app, rig.cx, |app| {
        app.service
            .as_ref()
            .is_some_and(|s| s.read().boards().count() == 1 && s.read().notes().count() == 2)
    });
    let id = rig.app.read_with(rig.cx, |app, _| {
        let vault = app.service.as_ref().unwrap().read();
        let note = vault.notes().find(|n| n.title() == "Nota").unwrap();
        note.id.clone()
    });
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_note(&id, window, cx);
        app.set_view(crate::settings::View::Edit, cx);
        app.focus_editor(window, cx);
    });
    rig.cx.run_until_parked();
    let offered = |rig: &mut Rig, text: &str| {
        rig.app.update(rig.cx, |app, cx| {
            let editor = app.tabs.active().unwrap().editor.clone();
            app.close_completion(cx);
            editor.update(cx, |field, cx| {
                field.set_text(text, cx);
                field.set_caret(text.len(), cx);
            });
            app.refresh_completion(&editor, true, cx);
            app.completion.as_ref().map_or(0, |c| c.hits.len())
        })
    };
    assert_eq!(offered(&mut rig, "[["), 2);
    assert_eq!(offered(&mut rig, "![["), 1);
}

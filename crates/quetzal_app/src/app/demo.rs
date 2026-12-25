//! Development: start in a given state, to take pictures. Not in the help.

use gpui::Context;

use super::QuetzalApp;
use quetzal_vault::{Root, RootKind};

/// Development (`--demo-caret`, `--demo-select`, `--open-help`): a state to take a picture of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Demo {
    /// Puts the caret after this text.
    pub caret: Option<String>,
    /// Selects this text.
    pub select: Option<String>,
    pub help: bool,
    /// `--open-board[=list|mine|settings]`.
    pub board: Option<String>,
    /// `--open-task <title>`.
    pub task: Option<String>,
    /// `--open-plans`.
    pub plans: bool,
    /// `--focus-mode`.
    pub focus: bool,
    /// `--demo-project <folder>`: mounts it as Selachi's projects are.
    pub project: Option<std::path::PathBuf>,
    /// `--open-note <name>`, and what to do on it: `--open-split`, `--review-panel` or
    /// `--demo-rename <name>`.
    pub note: Option<String>,
    pub split: bool,
    pub sheet: bool,
    /// `--demo-changes`: the box of "Pedir cambios".
    pub changes: bool,
    pub rename: Option<String>,
    /// `--open-documents`: the list of documents.
    pub documents: bool,
    /// `--open-canvas <path>`, and `--canvas-bench` to measure it.
    pub canvas: Option<std::path::PathBuf>,
    pub bench: bool,
    /// `--open-canvases`: the list of boards.
    pub canvases: bool,
    /// `--canvas-demo <state>`, with `--open-canvas`.
    pub canvas_demo: Option<String>,
    /// `--demo-import <path>`: imports it, to show the report.
    pub import: Option<std::path::PathBuf>,
    /// `--scroll-bench`, with `--open-note`.
    pub scroll: bool,
    /// `--open-day <YYYY-MM-DD>` of the diary, and `--open-calendar` over it.
    pub day: Option<String>,
    pub calendar: bool,
    /// `--open-carry`, `--open-capture <text>` and `--open-release <version>`, the last one
    /// accepted too with `--demo-make`.
    pub carry: bool,
    pub capture: Option<String>,
    pub release: Option<String>,
    pub make: bool,
}

impl QuetzalApp {
    /// Development: see [`Demo`].
    pub(super) fn seed_demo(&mut self, cx: &mut Context<Self>) {
        let mut demo = std::mem::take(&mut self.typing.demo);
        if let Some(project) = demo.project.take() {
            self.mount_demo(project, demo, cx);
            return;
        }
        if let Some(path) = demo.import.take() {
            self.canvas.open = true;
            self.import_boards(vec![path], cx);
        }
        if std::mem::take(&mut demo.scroll) {
            self.scroll_bench = Some(Default::default());
        }
        self.seed_review(&mut demo, cx);
        self.seed_canvas(&mut demo, cx);
        self.seed_board(demo.board.take(), demo.task.take(), cx);
        self.seed_diary(&mut demo, cx);
        self.seed_dialogs(&mut demo, cx);
        if demo.plans || demo.focus {
            let (window, plans, focus) = (self.window, demo.plans, demo.focus);
            cx.defer(move |cx| {
                // A failed update means the window is gone.
                let _ = window.update(cx, |app, window, cx| {
                    if plans {
                        app.go_to(super::Nav::Plans, window, cx);
                    }
                    if focus {
                        app.toggle_focus_mode(cx);
                    }
                });
            });
        }
        if demo.caret.is_none() && demo.select.is_none() && !demo.help {
            return;
        }
        if let Some(editor) = self.tabs.active().map(|t| t.editor.clone()) {
            let text = editor.read(cx).text().to_string();
            let select = demo
                .select
                .and_then(|s| text.find(&s).map(|at| at..at + s.len()));
            let caret = demo
                .caret
                .and_then(|s| text.find(&s).map(|at| at + s.len()));
            if let Some(range) = select {
                editor.update(cx, |field, cx| field.set_selection(range, cx));
            } else if let Some(at) = caret {
                editor.update(cx, |field, cx| field.set_caret(at, cx));
                self.refresh_completion(&editor, true, cx);
            }
        }
        let (window, help) = (self.window, demo.help);
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                app.focus_editor(window, cx);
                if help {
                    app.open_help(window, cx);
                }
            });
        });
    }

    /// A day of the diary.
    fn seed_diary(&mut self, demo: &mut Demo, cx: &mut Context<Self>) {
        let calendar = std::mem::take(&mut demo.calendar);
        let Some(day) = demo
            .day
            .take()
            .and_then(|d| eco_journal::Day::parse_iso(&d))
        else {
            return;
        };
        let window = self.window;
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                app.show_journal_day(day, window, cx);
                if calendar {
                    app.toggle_calendar(super::CalendarFrom::Note, cx);
                }
            });
        });
    }

    /// Quick capture and the dialogs of the diary, once what they sit on is up.
    fn seed_dialogs(&mut self, demo: &mut Demo, cx: &mut Context<Self>) {
        let carry = std::mem::take(&mut demo.carry);
        let (capture, release) = (demo.capture.take(), demo.release.take());
        let make = std::mem::take(&mut demo.make);
        if !carry && capture.is_none() && release.is_none() {
            return;
        }
        let window = self.window;
        let pause = |cx: &gpui::AsyncApp| {
            let settle = std::time::Duration::from_secs(2);
            cx.background_executor().timer(settle)
        };
        cx.spawn(async move |_, cx| {
            pause(cx).await;
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                if carry {
                    let Some(service) = &app.service else {
                        return;
                    };
                    let found =
                        super::journal::waiting(&service.read(), super::system_day(), &app.diary());
                    app.journal.data.carry = found;
                    app.ask_carry(cx);
                }
                if let Some(text) = capture {
                    app.open_capture(window, cx);
                    if let Some(open) = &app.capture {
                        open.field.update(cx, |f, cx| f.set_text(&text, cx));
                    }
                }
                if release.is_some() {
                    app.ask_release(window, cx);
                }
            });
            let Some(version) = release else {
                return;
            };
            pause(cx).await;
            let _ = window.update(cx, |app, window, cx| {
                if let Some(super::Dialog::Release(state)) = &app.dialog {
                    let field = state.version.clone();
                    field.update(cx, |f, cx| f.set_text(&version, cx));
                    if make {
                        app.confirm_dialog(window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// A board or the list of boards.
    fn seed_canvas(&mut self, demo: &mut Demo, cx: &mut Context<Self>) {
        let (path, bench) = (demo.canvas.take(), std::mem::take(&mut demo.bench));
        let list = std::mem::take(&mut demo.canvases);
        let state = demo.canvas_demo.take();
        if path.is_none() && !list {
            return;
        }
        let window = self.window;
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| match path {
                Some(path) => {
                    let path = std::path::absolute(&path).unwrap_or(path);
                    app.open_canvas(path, window, cx);
                    // The panel of the board's links is the window's.
                    app.canvas.side_shown = state.as_deref() == Some("links");
                    if state.as_deref() == Some("convert-menu") {
                        app.tasks.menu = Some("convert-column".into());
                    }
                    app.canvas.view.update(cx, |view, _| view.demo = state);
                    if bench {
                        app.canvas
                            .view
                            .update(cx, |view, _| view.bench = Some(Default::default()));
                    }
                }
                None => app.go_to(super::Nav::Canvases, window, cx),
            });
        });
    }

    fn mount_demo(&mut self, project: std::path::PathBuf, demo: Demo, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let name = project
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let notes = eco_notes::project_notes_dir(&project);
        let mounted = service.mount(vec![
            Root::new(notes, RootKind::SelachiProject { name: name.clone() }),
            Root::project_docs(&project, name, Vec::new()),
        ]);
        cx.spawn(async move |this, cx| {
            let Ok((_, changes)) = mounted.await else {
                return;
            };
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.on_changes(&changes, cx);
                app.typing.demo = demo;
                app.seed_demo(cx);
            });
        })
        .detach();
    }

    /// The plan and document states.
    fn seed_review(&mut self, demo: &mut Demo, cx: &mut Context<Self>) {
        let (note, rename) = (demo.note.take(), demo.rename.take());
        let (split, sheet, documents) = (demo.split, demo.sheet, demo.documents);
        let changes = demo.changes;
        if note.is_none() && !documents {
            return;
        }
        let window = self.window;
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                if documents {
                    app.go_to(super::Nav::Plans, window, cx);
                    app.show_documents(true, cx);
                }
                let found = note.and_then(|n| app.service.as_ref()?.read().resolve_link(&n));
                let Some(id) = found else {
                    return;
                };
                app.open_note(&id, window, cx);
                if let Some(name) = rename {
                    app.rename_note(id, name, cx);
                }
                app.planning.sheet = sheet;
                if split {
                    app.open_split(cx);
                }
                if changes {
                    app.open_comment(true, window, cx);
                }
            });
        });
    }
}

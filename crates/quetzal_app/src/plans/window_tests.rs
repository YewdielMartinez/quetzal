//! Plans and documents in the real window (GPUI's headless test platform) on temporary folders.

use gpui::TestAppContext;
use quetzal_vault::PlanStatus;

use crate::app::Nav;
use crate::tasks::window_tests::{open, until, Rig};

const PLAN: &str = "---\ntype: plan\nstatus: review\n---\n## Alcance\n\n## Pasos\n\n- [ ] Crear tabla\n- [x] Ya estaba\n\n```\n- [ ] dentro de código\n```\n";

impl Rig<'_> {
    pub(super) fn plans(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.go_to(Nav::Plans, window, cx);
        });
        until(&self.app, self.cx, |app| app.planning.loaded);
    }
}

#[gpui::test]
fn planes_lists_filters_and_creates(cx: &mut TestAppContext) {
    let mut rig = open(
        cx,
        &[
            ("Ruta.md", PLAN.to_string()),
            (
                "Otro.md",
                "---\ntype: plan\nstatus: draft\nproject: demo\n---\nx\n".to_string(),
            ),
            ("Nota.md", "no soy un plan".to_string()),
        ],
    );
    rig.plans();
    rig.app.update(rig.cx, |app, cx| {
        assert_eq!(app.planning.visible().len(), 2);
        app.filter_plans(|p| p.state = Some(PlanStatus::Review), cx);
        assert_eq!(app.planning.rows[app.planning.visible()[0]].title, "Ruta");
        app.filter_plans(|p| p.state = None, cx);
        assert_eq!(app.planning.projects(), ["demo", "Personal"]);
        app.filter_plans(|p| p.project = Some("demo".into()), cx);
        assert_eq!(app.planning.visible().len(), 1);
        app.show_documents(true, cx);
        assert!(app.planning.visible().is_empty());
        app.show_documents(false, cx);
    });
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.new_plan(window, cx);
        let Some(crate::app::Dialog::NewNote { field, .. }) = &app.dialog else {
            panic!("no dialog");
        };
        let field = field.clone();
        field.update(cx, |f, cx| f.set_text("Nuevo", cx));
        app.confirm_dialog(window, cx);
    });
    rig.wait_file("Nuevo.md", "type: plan");
}

impl Rig<'_> {
    /// Opens a note and waits for what the panel says about it.
    pub(super) fn open_review(&mut self, name: &str) {
        until(&self.app, self.cx, |app| app.service.is_some());
        self.app.update_in(self.cx, |app, window, cx| {
            let id = app.service.as_ref().unwrap().read().resolve_link(name);
            app.open_note(&id.unwrap(), window, cx);
        });
        self.wait_review(|_| true);
    }

    pub(super) fn wait_review(&mut self, done: impl Fn(&super::review::Review) -> bool) {
        until(&self.app, self.cx, |app| {
            app.context
                .as_ref()
                .is_some_and(|c| Some(&c.id) == app.tabs.active().map(|t| &t.id))
                && app
                    .context
                    .as_ref()
                    .and_then(|c| c.review.as_ref())
                    .is_some_and(&done)
        });
    }

    pub(super) fn review(&mut self) -> super::review::Review {
        self.app.read_with(self.cx, |app, _| {
            app.context.as_ref().unwrap().review.clone().unwrap()
        })
    }

    pub(super) fn comment(&mut self, changes: bool, heading: Option<&str>, text: &str) {
        let heading = heading.map(|name| {
            let found = self.review().headings.into_iter().find(|h| h.text == name);
            let found = found.unwrap();
            (found.key, found.text)
        });
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_comment(changes, window, cx);
            app.comment_on(heading, cx);
            let field = app.planning.form.as_ref().unwrap().field.clone();
            field.update(cx, |f, cx| f.set_text(text, cx));
            app.send_comment(cx);
        });
        until(&self.app, self.cx, |app| app.planning.form.is_none());
    }
}

#[gpui::test]
fn reviewing_a_plan_never_touches_its_text(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Ruta.md", PLAN.to_string())]);
    rig.open_review("Ruta");
    let body = PLAN.split_once("---\n## ").unwrap().1;
    rig.comment(false, Some("Alcance"), "muy amplio");
    rig.wait_review(|r| r.comments.len() == 1);
    rig.comment(true, None, "");
    rig.wait_file("Ruta.md", "status: changes-requested");
    rig.wait_review(|r| r.status == Some(PlanStatus::ChangesRequested));
    rig.app.update(rig.cx, |app, cx| {
        app.set_review_state(PlanStatus::Approved, cx);
    });
    rig.wait_file("Ruta.md", "status: approved");
    rig.wait_review(|r| r.status == Some(PlanStatus::Approved) && !r.changed);
    assert!(rig.read("Ruta.md").ends_with(body));

    // The heading goes: the comment stays, without a place; and the text changed.
    let changed = rig.read("Ruta.md").replace("## Alcance", "## Límites");
    std::fs::write(rig.vault.join("Ruta.md"), changed).unwrap();
    rig.wait_review(|r| r.changed && r.unplaced().count() == 1);
    assert_eq!(rig.review().comments[0].title, "Alcance");
}

#[gpui::test]
fn a_decision_waits_for_the_text_the_user_saw(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Ruta.md", PLAN.to_string())]);
    rig.open_review("Ruta");
    // Typed and not saved yet, while the file changes underneath.
    let editor = rig
        .app
        .read_with(rig.cx, |app, _| app.tabs.active().unwrap().editor.clone());
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_comment(false, window, cx);
        let field = app.planning.form.as_ref().unwrap().field.clone();
        field.update(cx, |f, cx| f.set_text("a medias", cx));
    });
    let disk = PLAN.replace("## Pasos", "## Otra cosa");
    std::fs::write(rig.vault.join("Ruta.md"), &disk).unwrap();
    // Before the watcher says anything, the editor still shows the old text.
    rig.app.update(rig.cx, |app, cx| {
        app.set_review_state(PlanStatus::Approved, cx);
    });
    until(&rig.app, rig.cx, |app| {
        app.tabs.active().unwrap().editor.clone() == editor
    });
    rig.wait_review(|r| r.headings.iter().any(|h| h.text == "Otra cosa"));
    assert_eq!(rig.read("Ruta.md"), disk);
    rig.app.read_with(rig.cx, |app, cx| {
        let form = app.planning.form.as_ref().unwrap();
        assert_eq!(form.field.read(cx).text(), "a medias");
    });
}

#[gpui::test]
fn splitting_a_plan_twice_does_not_repeat_tasks(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Ruta.md", PLAN.to_string())]);
    rig.open_review("Ruta");
    rig.app.update(rig.cx, |app, cx| app.open_split(cx));
    rig.app.update_in(rig.cx, |app, window, cx| {
        let split = app.planning.split.as_ref().unwrap();
        let shown: Vec<(&str, bool)> = split
            .items
            .iter()
            .map(|i| (i.candidate.title.as_str(), i.checked))
            .collect();
        assert_eq!(
            shown,
            [
                ("Alcance", false),
                ("Pasos", false),
                ("Crear tabla", true),
                ("Ya estaba", false)
            ]
        );
        assert!(
            !app.vault_dir.join("Tareas").exists(),
            "a preview writes nothing"
        );
        let field = split.items[2].field.clone();
        field.update(cx, |f, cx| f.set_text("Crear la tabla de usuarios", cx));
        app.check_split(0, true, cx);
        app.confirm_split(window, cx);
        // A second click while it writes does nothing.
        app.confirm_split(window, cx);
    });
    rig.wait_file("Tareas/Crear la tabla de usuarios.md", "plan-key: c-");
    rig.wait_review(|r| r.tasks.len() == 2);
    assert!(rig
        .read("Tareas/Crear la tabla de usuarios.md")
        .contains("[[Ruta]]"));
    rig.app.update(rig.cx, |app, cx| app.open_split(cx));
    rig.app.read_with(rig.cx, |app, _| {
        let split = app.planning.split.as_ref().unwrap();
        let created: Vec<bool> = split.items.iter().map(|i| i.candidate.created).collect();
        assert_eq!(created, [true, false, true, false]);
        assert_eq!(split.chosen(), 0);
    });
    assert_eq!(
        std::fs::read_dir(rig.vault.join("Tareas"))
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|x| x == "md")
            })
            .count(),
        2
    );
}

#[gpui::test]
fn a_repository_document_is_reviewed_and_linked_beside_it(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Idea.md", "una nota".to_string())]);
    let project = rig.dir.path().join("demo");
    let readme = "# Demo\n\n## Uso\n\ntexto\n";
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("README.md"), readme).unwrap();
    until(&rig.app, rig.cx, |app| app.service.is_some());
    let mounted = rig.app.read_with(rig.cx, |app, _| {
        let docs = quetzal_vault::Root::project_docs(&project, "demo", Vec::new());
        app.service.as_ref().unwrap().mount(vec![docs])
    });
    futures::executor::block_on(mounted).unwrap();
    rig.open_review("README");
    assert_eq!(rig.review().status, None);
    rig.comment(false, Some("Uso"), "falta un ejemplo");
    rig.app.update(rig.cx, |app, cx| {
        app.set_review_state(PlanStatus::Approved, cx);
    });
    rig.wait_review(|r| r.status == Some(PlanStatus::Approved) && r.comments.len() == 1);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_link_picker(window, cx);
        let idea = app.link_choices(cx).into_iter().find(|c| c.title == "Idea");
        app.add_review_link(&idea.unwrap().id, cx);
    });
    rig.wait_review(|r| r.links.len() == 1 && r.links[0].removable);
    assert_eq!(rig.review().links[0].label, "Idea");
    let file = || std::fs::read_to_string(project.join("README.md")).unwrap();
    assert_eq!(file(), readme);

    std::fs::write(project.join("README.md"), format!("{readme}más\n")).unwrap();
    rig.wait_review(|r| r.changed);
    let text = rig.review().links[0].text.clone();
    rig.app
        .update(rig.cx, |app, cx| app.remove_review_link(text, cx));
    rig.wait_review(|r| r.links.is_empty());
}

#[gpui::test]
fn renaming_asks_before_touching_repository_files(cx: &mut TestAppContext) {
    let rig = open(cx, &[("Idea.md", "una".to_string())]);
    let project = rig.dir.path().join("demo");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("README.md"), "ver [[Idea]]\n").unwrap();
    until(&rig.app, rig.cx, |app| app.service.is_some());
    let mounted = rig.app.read_with(rig.cx, |app, _| {
        let docs = quetzal_vault::Root::project_docs(&project, "demo", Vec::new());
        app.service.as_ref().unwrap().mount(vec![docs])
    });
    futures::executor::block_on(mounted).unwrap();
    let file = || std::fs::read_to_string(project.join("README.md")).unwrap();
    for (from, to, rewrite) in [("Idea", "Plan B", false), ("Plan B", "Plan C", true)] {
        // The second time the document has to name it again.
        if rewrite {
            let readme = project.join("README.md");
            std::fs::write(&readme, "ver [[Plan B]]\n").unwrap();
            // Told directly: the watch of a folder mounted a moment ago may not be up yet.
            let told = rig.app.read_with(rig.cx, |app, _| {
                let service = app.service.as_ref().unwrap();
                service.submit(move |vault| vault.apply_changes(&[readme]))
            });
            futures::executor::block_on(told).unwrap();
        }
        rig.app.update(rig.cx, |app, cx| {
            let id = app.service.as_ref().unwrap().read().resolve_link(from);
            app.rename_note(id.unwrap(), to.into(), cx);
        });
        until(&rig.app, rig.cx, |app| {
            matches!(app.dialog, Some(crate::app::Dialog::Documents { .. }))
        });
        rig.app.update_in(rig.cx, |app, window, cx| {
            if rewrite {
                app.rewrite_documents(window, cx);
            } else {
                app.confirm_dialog(window, cx);
            }
        });
        if rewrite {
            until(&rig.app, rig.cx, |_| file().contains("[[Plan C]]"));
        } else {
            rig.cx.run_until_parked();
            assert_eq!(file(), "ver [[Idea]]\n");
        }
    }
}

#[gpui::test]
fn the_tree_marks_a_note_only_while_it_is_shown(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Ruta.md", PLAN.to_string())]);
    rig.open_review("Ruta");
    let shown = |rig: &mut Rig| {
        rig.app
            .read_with(rig.cx, |app, _| app.shown_note().is_some())
    };
    assert!(shown(&mut rig));
    for nav in [Nav::Tasks, Nav::Plans, Nav::Graph] {
        rig.app
            .update_in(rig.cx, |app, window, cx| app.go_to(nav, window, cx));
        assert!(!shown(&mut rig), "{nav:?}");
    }
}

/// `cargo test --release -p quetzal_app opening_planes_perf -- --ignored --nocapture`
#[gpui::test]
#[ignore = "measurement"]
fn opening_planes_perf(cx: &mut TestAppContext) {
    let mut files = Vec::new();
    for p in 0..200 {
        let text = format!("---\ntype: plan\nstatus: review\n---\n## Pasos\n\n- [ ] paso {p}\n");
        files.push((format!("Planes/Plan {p:03}.md"), text));
    }
    for t in 0..1000u32 {
        let extra = format!("plan: \"[[Plan {:03}]]\"\n", t % 200);
        let text = crate::tasks::load::tests::task_text(t, "todo", &extra);
        files.push((format!("Tareas/Tarea {t:04}.md"), text));
    }
    let files: Vec<(&str, String)> = files.iter().map(|(n, t)| (n.as_str(), t.clone())).collect();
    let rig = open(cx, &files);
    until(&rig.app, rig.cx, |app| !app.rows.is_empty());
    let median = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let shared = rig
        .app
        .read_with(rig.cx, |app, _| app.service.as_ref().unwrap().shared());
    let read = (0..9)
        .map(|_| {
            let started = std::time::Instant::now();
            let rows = super::model::rows(&crate::service::read(&shared));
            assert_eq!(rows.iter().map(|r| r.total).sum::<usize>(), 1000);
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let opened = (0..9)
        .map(|_| {
            rig.app
                .update_in(rig.cx, |app, window, cx| app.go_to(Nav::Notes, window, cx));
            rig.cx.run_until_parked();
            let started = std::time::Instant::now();
            rig.app
                .update_in(rig.cx, |app, window, cx| app.go_to(Nav::Plans, window, cx));
            while !rig.app.read_with(rig.cx, |app, _| app.planning.loaded) {
                rig.cx.run_until_parked();
            }
            rig.cx.run_until_parked();
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    let review = (0..9)
        .map(|_| {
            let vault = crate::service::read(&shared);
            let id = vault.resolve_link("Plan 000").unwrap();
            let started = std::time::Instant::now();
            assert_eq!(super::review::describe(&vault, &id).unwrap().tasks.len(), 5);
            started.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    println!(
        "PERF median ms: rows {:.1}, open Planes {:.1}, one plan's review {:.1}",
        median(read),
        median(opened),
        median(review)
    );
}

#[gpui::test]
fn linked_tasks_show_the_columns_of_their_board(cx: &mut TestAppContext) {
    let task = "---\ntype: task\nid: t-abc123\nstatus: todo\nplan: \"[[Ruta]]\"\n---\n";
    let columns = "---\ntype: board\ncolumns: [todo=Pendiente, done=Lista]\n---\n";
    let mut rig = open(
        cx,
        &[
            ("Ruta.md", PLAN.to_string()),
            ("Tareas/Una.md", task.to_string()),
            ("Tareas/Tablero.md", columns.to_string()),
        ],
    );
    rig.open_review("Ruta");
    rig.wait_review(|r| r.tasks.len() == 1 && r.tasks[0].status == "Pendiente");
}

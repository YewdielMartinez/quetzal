//! The index in the background: opening it, following its changes and mounting folders.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, Context, PathPromptOptions};
use quetzal_vault::{hosts, ChangeSet, Root};

use super::palette::{boards_of, index_of, IndexEntry};
use super::QuetzalApp;
use crate::roots::{self, Hosts};
use crate::service::{self, Event};
use crate::settings::Folder;
use crate::tree::{Row, Tree};

impl QuetzalApp {
    /// Opens the index and listens to it. Replaces the one already open.
    pub(super) fn start_vault(&mut self, cx: &mut Context<Self>) {
        self.service = None;
        let vault = self.vault_dir.clone();
        let folders = self.settings.folders.clone();
        let docs = self.settings.project_docs.clone();
        let (selachi, dronte) = (
            self.auto_mount && self.settings.auto_mount_selachi,
            self.auto_mount && self.settings.auto_mount_dronte,
        );
        let mut events = service::start(move || {
            let apps = Hosts::detect(selachi, dronte);
            roots::build(&vault, &folders, apps.as_ref(), &docs)
        });
        self.events_task = Some(cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                let alive = this.update(cx, |app, cx| app.on_vault_event(event, cx));
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    fn on_vault_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Ready(Ok(service)) => {
                self.service = Some(Arc::new(service));
                self.rebuild_tree(cx);
                self.restore_tabs(cx);
                if std::mem::take(&mut self.open_completion) {
                    self.seed_completion(cx);
                }
                self.seed_demo(cx);
                self.replay_waiting(cx);
                self.reload_tasks(cx);
                self.reload_plans(cx);
                self.reload_canvases(cx);
            }
            Event::Ready(Err(e)) => self.notify_user(format!("No se abrió la bóveda: {e}"), cx),
            Event::Warning(warning) => self.notify_user(warning, cx),
            Event::Changed(changes) => self.on_changes(&changes, cx),
        }
    }

    /// Selachi's database, when its projects are mounted on their own.
    fn selachi_db(&self) -> Option<PathBuf> {
        if !(self.auto_mount && self.settings.auto_mount_selachi) {
            return None;
        }
        Hosts::detect(true, false).map(|apps| apps.selachi_data_dir.join("state.db"))
    }

    /// Reads Selachi's project list off the UI thread. Empty when not wanted or unreadable.
    pub(crate) fn selachi_projects(&self, wanted: bool, cx: &App) -> gpui::Task<Vec<Root>> {
        let db = self.selachi_db().filter(|_| wanted);
        let docs = self.settings.project_docs.clone();
        cx.background_spawn(async move {
            let mut projects = db
                .and_then(|db| hosts::selachi_project_roots(&db).ok())
                .unwrap_or_default();
            let documentation = roots::docs_roots(&projects, &docs);
            projects.extend(documentation);
            projects
        })
    }

    /// Mounts the projects Selachi added since the vault was opened.
    pub(super) fn mount_new_projects(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let list = self.selachi_projects(true, cx);
        cx.spawn(async move |this, cx| {
            let projects = list.await;
            if projects.is_empty() {
                return;
            }
            let Ok((true, changes)) = service.mount(projects).await else {
                return;
            };
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| app.on_changes(&changes, cx));
        })
        .detach();
    }

    pub(crate) fn on_changes(&mut self, changes: &ChangeSet, cx: &mut Context<Self>) {
        self.embeds.changed();
        self.apply_to_tabs(changes, cx);
        self.rebuild_tree(cx);
        self.refresh_context(cx);
        self.reload_tasks(cx);
        self.reload_plans(cx);
        self.reload_canvases(cx);
        // An agent may have added to the board on screen.
        self.canvas.view.update(cx, |view, cx| view.check_disk(cx));
        self.refresh_cards(cx);
    }

    /// Call after a write of our own: the watcher reports nothing for those.
    pub(crate) fn after_write(&mut self, cx: &mut Context<Self>) {
        self.embeds.changed();
        self.sync_tabs(cx);
        self.rebuild_tree(cx);
        self.refresh_context(cx);
        self.reload_tasks(cx);
        self.reload_plans(cx);
        self.refresh_cards(cx);
        cx.notify();
    }

    pub(super) fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        self.graph
            .update(cx, |g, cx| g.invalidate(shared.clone(), cx));
        let build = cx.background_spawn(async move {
            let vault = service::read(&shared);
            (
                Tree::from_vault(&vault),
                index_of(&vault),
                boards_of(&vault),
            )
        });
        self.tree_task = Some(cx.spawn(async move |this, cx| {
            let (tree, index, boards): (Tree, Vec<IndexEntry>, _) = build.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.tree = Arc::new(tree);
                app.index = Arc::new(index);
                app.board_index = Arc::new(boards);
                app.rows = app.visible_rows();
                app.refresh_palette(cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn visible_rows(&self) -> Vec<Row> {
        self.tree
            .rows(&self.collapsed, self.settings.show_task_files)
    }

    pub fn toggle_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_string());
        }
        self.rows = self.visible_rows();
        self.persist();
        cx.notify();
    }

    /// Asks for a folder and mounts it.
    pub fn mount_folder(&mut self, read_only: bool, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Montar".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                for path in paths {
                    if !app.settings.folders.iter().any(|f| f.path == path) {
                        app.settings.folders.push(Folder { path, read_only });
                    }
                }
                app.remount(cx);
            });
        })
        .detach();
    }

    pub fn unmount_folder(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.settings.folders.retain(|f| {
            f.path.components().collect::<PathBuf>() != path.components().collect::<PathBuf>()
        });
        self.remount(cx);
    }

    pub(super) fn remount(&mut self, cx: &mut Context<Self>) {
        if !self.flush_all(cx) {
            return;
        }
        self.persist();
        // Its folders may not be mounted any more.
        self.tasks.detail = None;
        self.tasks.data = Default::default();
        // The board was written by the flush above.
        self.canvas.view.update(cx, |view, cx| view.close(cx));
        self.canvas.editing = false;
        // Tab ids belong to the old index; they are reopened from the settings.
        self.tabs.clear();
        self.restored = false;
        self.context = None;
        self.start_vault(cx);
        cx.notify();
    }
}

//! Plans and project documents: the list, and the review of the one that is open. The rules and
//! the files are `eco_tasks`' and `quetzal_vault`'s; `ui/plans` draws.

mod links;
pub mod model;
pub mod review;
pub mod split;

#[cfg(test)]
mod window_tests;

use std::sync::Arc;

use gpui::{AppContext as _, Context, Task, UniformListScrollHandle, Window};
use quetzal_vault::PlanStatus;

use self::model::Row;
use crate::app::QuetzalApp;
use crate::service;
use crate::templates;

#[derive(Default)]
pub struct PlanUi {
    /// Read while the list is on screen.
    pub rows: Arc<Vec<Row>>,
    pub loaded: bool,
    load_task: Option<Task<()>>,
    /// "Documentos" in place of "Planes".
    pub documents: bool,
    pub state: Option<PlanStatus>,
    pub project: Option<String>,
    pub scroll: UniformListScrollHandle,
    /// The comment box of the open note.
    pub form: Option<review::Form>,
    /// The review sections shown in place of the note, in a narrow window.
    pub sheet: bool,
    /// The search box of "+ Vínculo".
    pub picker: Option<links::Picker>,
    /// The preview of "Dividir en tareas".
    pub split: Option<split::Split>,
}

impl PlanUi {
    /// The rows the filters leave, as indexes into `rows`.
    pub fn visible(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.document == self.documents)
            .filter(|(_, r)| self.state.is_none_or(|s| r.status == Some(s)))
            .filter(|(_, r)| self.project.as_ref().is_none_or(|p| &r.project == p))
            .map(|(i, _)| i)
            .collect()
    }

    /// The projects with something of the kind shown; the chosen one stays.
    pub fn projects(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.document == self.documents)
            .map(|r| r.project.clone())
            .chain(self.project.clone())
            .collect();
        out.sort_by_key(|p| p.to_lowercase());
        out.dedup();
        out
    }
}

impl QuetzalApp {
    /// Reads the plans again, off the UI thread, only while the list is on screen.
    pub(crate) fn reload_plans(&mut self, cx: &mut Context<Self>) {
        if !self.plans_open {
            self.planning.loaded = false;
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        let work = cx.background_spawn(async move { model::rows(&service::read(&shared)) });
        self.planning.load_task = Some(cx.spawn(async move |this, cx| {
            let rows = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.planning.rows = Arc::new(rows);
                app.planning.loaded = true;
                cx.notify();
            });
        }));
    }

    pub fn show_documents(&mut self, documents: bool, cx: &mut Context<Self>) {
        self.planning.documents = documents;
        // Documents mostly have no state; the project may have no document.
        self.planning.state = None;
        self.planning.project = None;
        cx.notify();
    }

    pub fn filter_plans(&mut self, change: impl FnOnce(&mut PlanUi), cx: &mut Context<Self>) {
        change(&mut self.planning);
        self.tasks.menu = None;
        cx.notify();
    }

    /// "Nuevo plan": the new note dialog with the plan template, in the project filtered.
    pub fn new_plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.planning.project.clone();
        let project = self.service.as_ref().and_then(|service| {
            let vault = service.read();
            vault.roots().iter().position(|r| {
                matches!(&r.kind, quetzal_vault::RootKind::SelachiProject { name }
                    if Some(name) == wanted.as_ref())
            })
        });
        let at = match project {
            Some(root) => (root, String::new()),
            None => (0, self.settings.new_note_folder.clone()),
        };
        self.ask_new_note(Some(at), window, cx);
        let template = templates::all(&self.vault_dir)
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case("plan"));
        self.choose_template(template, cx);
    }
}

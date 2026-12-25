//! What the right panel says about the active note. Scanning every body happens off the UI
//! thread.

use gpui::{AppContext as _, Context};
use quetzal_vault::{NoteId, NoteKind, Vault};

use super::linked::{boards_linking, BoardRef};
use super::QuetzalApp;
use crate::plans::review::{self, Review};
use crate::service;

/// More than this is not read in a side panel.
const MAX_MENTIONS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub id: NoteId,
    pub title: String,
    /// The mentioning line, for unlinked mentions.
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteContext {
    pub id: NoteId,
    pub kind: NoteKind,
    pub project: Option<String>,
    pub source: Option<String>,
    pub tags: Vec<String>,
    pub backlinks: Vec<Reference>,
    pub mentions: Vec<Reference>,
    /// The boards that point at it.
    pub boards: Vec<BoardRef>,
    /// For plans and project documents.
    pub review: Option<Review>,
}

pub fn describe(vault: &Vault, id: &NoteId) -> Option<NoteContext> {
    let note = vault.get(id)?;
    let backlinks = vault
        .backlinks(id)
        .into_iter()
        .map(|n| Reference {
            id: n.id.clone(),
            title: n.title().to_string(),
            text: None,
        })
        .collect();
    let mentions = vault
        .unlinked_mentions(id)
        .into_iter()
        .take(MAX_MENTIONS)
        .filter_map(|m| {
            Some(Reference {
                title: vault.get(&m.id)?.title().to_string(),
                text: Some(m.text.trim().to_string()),
                id: m.id,
            })
        })
        .collect();
    Some(NoteContext {
        id: id.clone(),
        kind: note.kind,
        project: note.project.clone(),
        source: note.source.clone(),
        tags: note.tags.clone(),
        backlinks,
        mentions,
        boards: boards_linking(vault, id),
        review: review::describe(vault, id),
    })
}

impl QuetzalApp {
    pub(super) fn refresh_context(&mut self, cx: &mut Context<Self>) {
        // Called whenever a note or the vault changes: the day panel is out of date too.
        self.journal.stale();
        let (Some(service), Some(tab)) = (&self.service, self.tabs.active()) else {
            self.context = None;
            self.context_task = None;
            return;
        };
        let (shared, id) = (service.shared(), tab.id.clone());
        // Another note's data is wrong; the same note's old data can stay until the new arrives.
        if self.context.as_ref().is_some_and(|c| c.id != id) {
            self.context = None;
        }
        let work = cx.background_spawn(async move { describe(&service::read(&shared), &id) });
        self.context_task = Some(cx.spawn(async move |this, cx| {
            let context = work.await;
            let _ = this.update(cx, |app, cx| {
                app.context = context;
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzal_vault::{Root, RootKind};

    #[test]
    fn backlinks_mentions_and_front_matter() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write("Alfa.md", "---\ntype: memory\nproject: demo\n---\nsoy #x");
        write("Beta.md", "ver [[Alfa]]");
        write("Gamma.md", "hablo de Alfa sin enlazar");
        let vault = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
        let id = vault.resolve_link("Alfa").unwrap();
        let context = describe(&vault, &id).unwrap();
        assert_eq!(context.kind, NoteKind::Memory);
        assert_eq!(context.project.as_deref(), Some("demo"));
        assert_eq!(context.tags, ["x"]);
        assert_eq!(context.backlinks[0].title, "Beta");
        assert_eq!(context.mentions[0].title, "Gamma");
    }
}

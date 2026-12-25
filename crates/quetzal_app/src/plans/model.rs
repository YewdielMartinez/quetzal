//! What the plan views show, read from the vault's index. No UI.

use std::collections::HashMap;

use quetzal_vault::{NoteId, NoteKind, NoteRecord, PlanStatus, ReviewState, Vault};

use crate::roots;

/// The order states are offered in.
pub const STATES: [PlanStatus; 5] = [
    PlanStatus::Draft,
    PlanStatus::Review,
    PlanStatus::Approved,
    PlanStatus::ChangesRequested,
    PlanStatus::Done,
];

pub fn state_label(status: PlanStatus) -> &'static str {
    match status {
        PlanStatus::Draft => "Borrador",
        PlanStatus::Review => "En revisión",
        PlanStatus::Approved => "Aprobado",
        PlanStatus::ChangesRequested => "Cambios pedidos",
        PlanStatus::Done => "Hecho",
    }
}

/// One plan or project document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: NoteId,
    pub title: String,
    /// "Personal" or the project's name.
    pub project: String,
    /// Where the file is, to tell two of one name apart.
    pub place: String,
    /// `None` for a document nobody reviewed.
    pub status: Option<PlanStatus>,
    /// "Cambió desde tu revisión".
    pub changed: bool,
    /// Linked tasks that are done, and all of them.
    pub done: usize,
    pub total: usize,
    /// A project document that is not a plan.
    pub document: bool,
}

/// "1 de 1 tarea", "Sin tareas".
pub fn progress_label(done: usize, total: usize) -> String {
    match total {
        0 => "Sin tareas".into(),
        1 => format!("{done} de 1 tarea"),
        _ => format!("{done} de {total} tareas"),
    }
}

/// The state of a plan or document and whether it changed since the user reviewed it.
///
/// A plan of Quetzal's own keeps its state in `status:`. A repository's file is never written,
/// so its state is the review's; what its own front matter says only counts for `draft` and
/// `review`, since only the user approves.
pub fn state_of(vault: &Vault, note: &NoteRecord) -> (Option<PlanStatus>, bool) {
    let (reviewed, changed) = match vault.review_state(&note.id) {
        Ok(ReviewState::Reviewed { status, .. }) => (status, false),
        Ok(ReviewState::Changed { status, .. }) => (status, true),
        _ => (None, false),
    };
    let written = note.front("status").and_then(PlanStatus::parse);
    let plan = note.kind == NoteKind::Plan;
    let status = if vault.is_repo_document(&note.id) {
        reviewed.or_else(|| {
            let proposed = written.filter(|s| matches!(s, PlanStatus::Draft | PlanStatus::Review));
            plan.then(|| proposed.unwrap_or(PlanStatus::Draft))
        })
    } else if plan {
        Some(written.unwrap_or(PlanStatus::Draft))
    } else {
        reviewed
    };
    (status, changed)
}

/// The project a note belongs to, as shown.
pub fn project_of(vault: &Vault, note: &NoteRecord) -> String {
    let root = vault
        .project_folder(note.root)
        .and_then(|_| vault.roots().get(note.root))
        .map(roots::label);
    root.or_else(|| note.project.clone())
        .unwrap_or_else(|| "Personal".into())
}

/// Every plan of the vault and the mounted projects, and every project document, by title.
pub fn rows(vault: &Vault) -> Vec<Row> {
    let tasks: HashMap<NoteId, Vec<NoteId>> = vault.plan_tasks();
    let mut rows: Vec<Row> = vault
        .notes()
        .filter(|n| matches!(n.kind, NoteKind::Plan | NoteKind::Document))
        // A template is not a plan.
        .filter(|n| !in_templates(&n.rel_path))
        .map(|note| {
            let linked = tasks.get(&note.id).map(Vec::as_slice).unwrap_or_default();
            let done = linked
                .iter()
                .filter(|id| {
                    let task = vault.get(id).and_then(NoteRecord::task);
                    task.is_some_and(|t| t.status == "done")
                })
                .count();
            let (status, changed) = state_of(vault, note);
            Row {
                id: note.id.clone(),
                title: note.title().to_string(),
                project: project_of(vault, note),
                place: vault.roots().get(note.root).map_or_else(
                    || note.rel_path.clone(),
                    |root| format!("{} · {}", roots::label(root), note.rel_path),
                ),
                status,
                changed,
                done,
                total: linked.len(),
                document: note.kind == NoteKind::Document,
            }
        })
        .collect();
    rows.sort_by_cached_key(|r| (r.title.to_lowercase(), r.place.clone()));
    rows
}

fn in_templates(rel: &str) -> bool {
    rel.split('/')
        .next()
        .is_some_and(|f| f.eq_ignore_ascii_case(crate::templates::FOLDER))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tasks::load::tests::{task_text, write};
    use quetzal_vault::{Root, RootKind};

    #[test]
    fn plans_and_documents_with_state_and_progress() {
        let dir = tempfile::tempdir().unwrap();
        let (vault_dir, project) = (dir.path().join("vault"), dir.path().join("demo"));
        write(
            vault_dir.join("Ruta.md"),
            "---\ntype: plan\nstatus: review\n---\n## Uno\n",
        );
        write(
            vault_dir.join("Plantillas/Plan.md"),
            "---\ntype: plan\n---\n",
        );
        write(
            vault_dir.join("Tareas/A.md"),
            &task_text(1, "done", "plan: \"[[Ruta]]\"\n"),
        );
        write(
            vault_dir.join("Tareas/B.md"),
            &task_text(2, "todo", "plan: \"[[Ruta]]\"\n"),
        );
        // A repository file cannot declare itself approved.
        write(
            project.join("docs/plans/Migrar.md"),
            "---\nstatus: approved\n---\n## Paso\n",
        );
        write(project.join("README.md"), "# demo\n");
        let vault = Vault::open(vec![
            Root::new(&vault_dir, RootKind::Vault),
            Root::project_docs(&project, "demo", Vec::new()),
        ])
        .unwrap();
        let all = rows(&vault);
        let found = |title: &str| all.iter().find(|r| r.title == title).unwrap();
        assert_eq!(all.len(), 3);
        let own = found("Ruta");
        assert_eq!((own.done, own.total), (1, 2));
        assert_eq!(own.status, Some(PlanStatus::Review));
        assert_eq!(own.project, "Personal");
        let repo = found("Migrar");
        assert_eq!(repo.status, Some(PlanStatus::Draft));
        assert_eq!(repo.project, "demo");
        assert!(found("README").document);
        assert_eq!(found("README").status, None);
    }
}

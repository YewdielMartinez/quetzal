//! Files the index cannot use as they are. None of them is ever rewritten.

use std::collections::HashSet;

use eco_tasks::Problem;

use crate::query::folder_of;
use crate::scan::key;
use crate::vault::Vault;

impl Vault {
    /// Broken task, plan and board front matter, repeated task ids and unreadable review files.
    pub fn problems(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut ids = HashSet::new();
        for note in self.notes() {
            if let Some(reason) = &note.problem {
                out.push(Problem {
                    path: note.path().to_path_buf(),
                    reason: reason.clone(),
                });
            }
            // `eco_tasks` needs ids to be unique inside a folder.
            if let Some(task) = &note.task {
                let folder = folder_of(&key(note.path())).to_string();
                if !ids.insert((folder, task.id.clone())) {
                    out.push(Problem {
                        path: note.path().to_path_buf(),
                        reason: format!("el id {} está repetido", task.id),
                    });
                }
            }
        }
        out.extend(self.reviews.broken.iter().cloned());
        out
    }
}

impl Vault {
    /// Whether the note is a file of a repository's documentation: its front matter is never
    /// added to, and its links and reviews are stored beside the project's notes.
    pub fn is_repo_document(&self, id: &crate::NoteId) -> bool {
        self.get(id)
            .is_some_and(|n| crate::scope::is_protected(&self.roots, n.path()))
    }
}

//! Mounted projects by their `eco_project` id. Nothing is created while looking: a project
//! without `project.json` simply has no id yet.

use std::collections::BTreeMap;
use std::path::PathBuf;

use eco_project::ProjectId;
use eco_tasks::{main_project_root, Problem};

use crate::model::RootKind;
use crate::scan::key;
use crate::vault::Vault;

/// A project with a mounted folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRef {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectLookup {
    Found(ProjectRef),
    /// Copies or clones with one id: the user says which; none is changed.
    Conflict(Vec<ProjectRef>),
    NotFound,
}

/// The ids of the mounted projects, as read when it was built.
#[derive(Debug, Default)]
pub struct ProjectIndex {
    by_id: BTreeMap<ProjectId, Vec<ProjectRef>>,
    /// `project.json` files that cannot be read.
    pub problems: Vec<Problem>,
}

impl ProjectIndex {
    pub fn lookup(&self, id: &ProjectId) -> ProjectLookup {
        match self.by_id.get(id).map(Vec::as_slice) {
            Some([one]) => ProjectLookup::Found(one.clone()),
            Some(many) => ProjectLookup::Conflict(many.to_vec()),
            None => ProjectLookup::NotFound,
        }
    }

    /// Ids that more than one project folder claims.
    pub fn conflicts(&self) -> Vec<(&ProjectId, &[ProjectRef])> {
        self.by_id
            .iter()
            .filter(|(_, found)| found.len() > 1)
            .map(|(id, found)| (id, found.as_slice()))
            .collect()
    }
}

impl Vault {
    /// The project folders with mounted notes or documentation, one each.
    pub fn mounted_projects(&self) -> Vec<ProjectRef> {
        let mut out: Vec<ProjectRef> = Vec::new();
        for root in &self.roots {
            let (name, path) = match &root.kind {
                RootKind::ProjectDocs { name, .. } => (name, Some(root.path.as_path())),
                // `<project>/.selachi/notes`.
                RootKind::SelachiProject { name } => {
                    (name, root.path.parent().and_then(std::path::Path::parent))
                }
                _ => continue,
            };
            let Some(path) = path else {
                continue;
            };
            if !out.iter().any(|p| key(&p.path) == key(path)) {
                out.push(ProjectRef {
                    name: name.clone(),
                    path: path.to_path_buf(),
                });
            }
        }
        out
    }

    /// Reads each mounted project's `project.json`; worktrees count as their main project.
    /// Touches the disk: not for the UI thread.
    pub fn project_index(&self) -> ProjectIndex {
        let mut index = ProjectIndex::default();
        for project in self.mounted_projects() {
            let file = match eco_project::read(&project.path) {
                Ok(Some(file)) => file,
                Ok(None) | Err(eco_project::ProjectError::RootMissing) => continue,
                Err(e) => {
                    index.problems.push(Problem {
                        path: project.path,
                        reason: e.to_string(),
                    });
                    continue;
                }
            };
            let main = key(&main_project_root(&project.path));
            let found = index.by_id.entry(file.id).or_default();
            match found
                .iter_mut()
                .find(|p| key(&main_project_root(&p.path)) == main)
            {
                Some(same) => {
                    if key(&project.path) == main {
                        *same = project;
                    }
                }
                None => found.push(project),
            }
        }
        index
    }
}

impl Vault {
    /// The project folder behind root number `root`: its notes or its documentation.
    pub fn project_folder(&self, root: usize) -> Option<&std::path::Path> {
        let root = self.roots.get(root)?;
        match &root.kind {
            RootKind::ProjectDocs { .. } => Some(&root.path),
            // `<project>/.selachi/notes`.
            RootKind::SelachiProject { .. } => root.path.parent()?.parent(),
            _ => None,
        }
    }
}

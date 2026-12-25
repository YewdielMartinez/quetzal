//! Which folders make up the index: the vault, Selachi's and Dronte's notes, manual folders and
//! the documentation of Selachi's projects.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use quetzal_vault::{hosts, Root, RootKind};

use crate::settings::{same_folder, Folder, ProjectDocsPref};

/// Where to look for the other apps. `None` when auto-mount is off.
pub struct Hosts {
    pub selachi_data_dir: PathBuf,
    /// Mount Selachi's project and global notes.
    pub selachi: bool,
    pub dronte_db: Option<PathBuf>,
}

impl Hosts {
    /// This machine's Selachi and Dronte, only the ones asked for.
    pub fn detect(selachi: bool, dronte: bool) -> Option<Self> {
        if !selachi && !dronte {
            return None;
        }
        Some(Self {
            // Dronte may keep its notes under it, so it is needed either way.
            selachi_data_dir: hosts::selachi_data_dir()?,
            selachi,
            dronte_db: hosts::default_dronte_db().filter(|_| dronte),
        })
    }
}

/// The documentation roots of the projects behind these `.selachi/notes` roots.
pub fn docs_roots(projects: &[Root], prefs: &[ProjectDocsPref]) -> Vec<Root> {
    projects
        .iter()
        .filter_map(|root| {
            let RootKind::SelachiProject { name } = &root.kind else {
                return None;
            };
            let project = root.path.parent()?.parent()?;
            let pref = prefs.iter().find(|p| same_folder(&p.path, project));
            if pref.is_some_and(|p| p.off) {
                return None;
            }
            let folders = pref.map(|p| p.folders.clone()).unwrap_or_default();
            Some(Root::project_docs(project, name.clone(), folders))
        })
        .collect()
}

/// The roots, vault first, without repeated folders or paths that are files.
pub fn build(
    vault: &Path,
    folders: &[Folder],
    apps: Option<&Hosts>,
    docs: &[ProjectDocsPref],
) -> (Vec<Root>, Vec<String>) {
    let mut roots = vec![Root::new(vault, RootKind::Vault)];
    let mut warnings = Vec::new();
    if let Some(apps) = apps.filter(|a| a.selachi) {
        match hosts::selachi_project_roots(&apps.selachi_data_dir.join("state.db")) {
            Ok(projects) => roots.extend(projects),
            Err(e) => warnings.push(format!("No se leyeron los proyectos de Selachi: {e}")),
        }
        let global = apps.selachi_data_dir.join("notes");
        if global.is_dir() {
            roots.push(Root::new(global, RootKind::SelachiGlobal));
        }
    }
    if let Some(apps) = apps {
        if let Some(db) = apps.dronte_db.as_ref().filter(|db| db.is_file()) {
            let dir = hosts::dronte_notes_dir(db, &apps.selachi_data_dir);
            roots.push(Root::new(dir, RootKind::Dronte));
        }
    }
    for folder in folders {
        let root = Root::new(&folder.path, RootKind::Manual);
        roots.push(if folder.read_only {
            root.read_only()
        } else {
            root
        });
    }
    // Last, so that the user's own notes keep their place.
    let documentation = docs_roots(&roots, docs);
    roots.extend(documentation);
    let mut seen = HashSet::new();
    roots.retain(|r| {
        !r.path.is_file() && seen.insert((r.path.to_string_lossy().to_lowercase(), r.is_docs()))
    });
    (roots, warnings)
}

/// The group title of a root in the tree.
pub fn label(root: &Root) -> String {
    match &root.kind {
        RootKind::Vault => "Bóveda".into(),
        RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => name.clone(),
        RootKind::SelachiGlobal => "Selachi global".into(),
        RootKind::Dronte => "Dronte".into(),
        RootKind::Manual => root.path.file_name().map_or_else(
            || root.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_first_folders_deduplicated_and_no_apps_without_auto_mount() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir(&vault).unwrap();
        std::fs::write(dir.path().join("file"), "x").unwrap();
        let folders = [
            Folder {
                path: vault.clone(),
                read_only: false,
            },
            Folder {
                path: dir.path().join("docs"),
                read_only: true,
            },
            Folder {
                path: dir.path().join("file"),
                read_only: false,
            },
        ];
        let (roots, warnings) = build(&vault, &folders, None, &[]);
        assert!(warnings.is_empty());
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].kind, RootKind::Vault);
        assert!(roots[1].read_only);
        assert_eq!(label(&roots[1]), "docs");
    }

    #[test]
    fn selachi_global_is_mounted_from_the_given_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("notes")).unwrap();
        let apps = Hosts {
            selachi_data_dir: dir.path().into(),
            selachi: true,
            dronte_db: None,
        };
        let (roots, _) = build(&dir.path().join("vault"), &[], Some(&apps), &[]);
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[1].kind, RootKind::SelachiGlobal);
    }

    #[test]
    fn each_project_gets_its_documentation_unless_turned_off() {
        let notes = |p: &str| {
            Root::new(
                Path::new(p).join(".selachi/notes"),
                RootKind::SelachiProject { name: p.into() },
            )
        };
        let prefs = [
            ProjectDocsPref {
                path: "a".into(),
                off: false,
                folders: vec!["wiki".into(), "../x".into()],
            },
            ProjectDocsPref {
                path: "B".into(),
                off: true,
                folders: Vec::new(),
            },
        ];
        let docs = docs_roots(&[notes("a"), notes("b"), notes("c")], &prefs);
        assert_eq!(
            docs,
            [
                Root::project_docs("a", "a", vec!["wiki".into()]),
                Root::project_docs("c", "c", Vec::new()),
            ]
        );
    }
}

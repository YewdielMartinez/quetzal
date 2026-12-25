//! What of a project folder is documentation, what git ignores there and which files must never
//! get front matter.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::Match;

use crate::model::{Root, RootKind};
use crate::scan::{key, under};

const DOC_FILES: [&str; 3] = ["readme.md", "claude.md", "agents.md"];
const DOCS: &str = "docs";

/// An extra documentation folder as `a/b`, or `None` when it cannot be one: outside the
/// project, hidden or a build folder.
pub(crate) fn clean_folder(text: &str) -> Option<String> {
    let text = text.trim().replace('\\', "/");
    let text = text.trim_end_matches('/');
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.ends_with(['.', ' '])
            && !part.contains(':')
            && !["target", "node_modules"].contains(&part.to_lowercase().as_str())
    };
    text.split('/').all(valid).then(|| text.to_string())
}

/// `docs` plus the valid extra folders, relative to the project.
pub(crate) fn folders(extra: &[String]) -> impl Iterator<Item = String> + '_ {
    std::iter::once(DOCS.to_string()).chain(extra.iter().filter_map(|e| clean_folder(e)))
}

fn within(rel: &str, dir: &str) -> bool {
    rel.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether `rel` (lowercase, `/` separated; `""` is the project itself) is documentation.
pub(crate) fn covers(extra: &[String], rel: &str) -> bool {
    rel.is_empty()
        || DOC_FILES.contains(&rel)
        || folders(extra).any(|dir| within(rel, &dir.to_lowercase()))
}

/// Whether `rel` is a folder that only has to be passed through to reach an extra folder.
pub(crate) fn leads_to(extra: &[String], rel: &str) -> bool {
    !rel.is_empty()
        && !covers(extra, rel)
        && folders(extra).any(|dir| within(&dir.to_lowercase(), rel))
}

/// `path_key` relative to `root_key`, both from [`key`].
pub(crate) fn relative<'a>(path_key: &'a str, root_key: &str) -> &'a str {
    path_key
        .strip_prefix(root_key)
        .unwrap_or(path_key)
        .trim_start_matches('/')
}

/// Whether the file at `path` belongs to a repository's documentation, whichever root indexes
/// it: the documentation of a mounted project (also when its documentation root is off) or of
/// any [`RootKind::ProjectDocs`]. A vault inside a project is Quetzal's own.
pub(crate) fn is_protected(roots: &[Root], path: &Path) -> bool {
    let path_key = key(path);
    roots.iter().any(|root| {
        let root_key = key(&root.path);
        let (project, extra): (&str, &[String]) = match &root.kind {
            RootKind::ProjectDocs { extra, .. } => (&root_key, extra),
            RootKind::SelachiProject { .. } => match root_key.strip_suffix("/.selachi/notes") {
                Some(project) => (project, &[]),
                None => return false,
            },
            _ => return false,
        };
        if !under(&path_key, project) {
            return false;
        }
        let rel = relative(&path_key, project);
        !rel.is_empty()
            && covers(extra, rel)
            && !roots.iter().any(|vault| {
                let vault_key = key(&vault.path);
                vault.kind == RootKind::Vault
                    && vault_key.len() > project.len()
                    && under(&path_key, &vault_key)
            })
    })
}

/// The `.gitignore` files read so far.
#[derive(Debug, Default)]
pub(crate) struct Ignores {
    files: HashMap<PathBuf, Option<Gitignore>>,
    tops: HashMap<PathBuf, PathBuf>,
}

fn matcher(dir: &Path, file: &Path) -> Option<Gitignore> {
    if !file.is_file() {
        return None;
    }
    let mut builder = GitignoreBuilder::new(dir);
    // git ignores case on Windows.
    builder.case_insensitive(cfg!(windows)).ok()?;
    // A bad line is skipped by git too; the rest of the file still counts.
    let _ = builder.add(file);
    builder.build().ok()
}

impl Ignores {
    pub fn clear(&mut self) {
        self.files.clear();
        self.tops.clear();
    }

    fn file(&mut self, dir: &Path, name: &str) -> Option<&Gitignore> {
        let file = dir.join(name);
        self.files
            .entry(file)
            .or_insert_with_key(|file| matcher(dir, file))
            .as_ref()
    }

    /// The repository folder above `project`, or `project` itself.
    fn top(&mut self, project: &Path) -> PathBuf {
        self.tops
            .entry(project.to_path_buf())
            .or_insert_with(|| {
                project
                    .ancestors()
                    .find(|dir| dir.join(".git").exists())
                    .unwrap_or(project)
                    .to_path_buf()
            })
            .clone()
    }

    /// Whether git ignores `path`, a file or folder inside `project`. As in git, nothing inside
    /// an ignored folder can be brought back.
    pub fn ignored(&mut self, project: &Path, path: &Path, is_dir: bool) -> bool {
        let top = self.top(project);
        let Ok(rel) = path.strip_prefix(&top) else {
            return false;
        };
        let parts: Vec<_> = rel.components().collect();
        let skip = project.components().count() - top.components().count();
        let mut dirs = vec![top.clone()];
        let mut current = top.clone();
        for (i, part) in parts.iter().enumerate() {
            current.push(part);
            let folder = is_dir || i + 1 < parts.len();
            // Folders above the project were chosen by mounting it.
            if i >= skip && self.matches(&top, &dirs, &current, folder) {
                return true;
            }
            dirs.push(current.clone());
        }
        false
    }

    /// The closest rule wins.
    fn matches(&mut self, top: &Path, dirs: &[PathBuf], path: &Path, is_dir: bool) -> bool {
        for dir in dirs.iter().rev() {
            if let Some(rules) = self.file(dir, ".gitignore") {
                match rules.matched(path, is_dir) {
                    Match::Ignore(_) => return true,
                    Match::Whitelist(_) => return false,
                    Match::None => {}
                }
            }
        }
        self.file(top, ".git/info/exclude")
            .is_some_and(|rules| rules.matched(path, is_dir).is_ignore())
    }
}

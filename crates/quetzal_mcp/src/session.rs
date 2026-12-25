//! Who is talking, from where, and which folders count in this call.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eco_tasks::{main_project_root, Actor, TaskStore, LOCK_FILE};
use quetzal_vault::{Root, RootKind, Vault};

use crate::{identity, paths};

/// The vault and every mounted folder, as the app would mount them.
pub struct Config {
    pub vault: PathBuf,
    pub roots: Vec<Root>,
    /// Folder of the diary inside the vault, as the settings keep it.
    pub journal_folder: String,
    /// Name of a day's note with `YYYY`, `YY`, `MM` and `DD`.
    pub daily_format: String,
    /// Whether agents may write in the diary.
    pub journal_agents: bool,
}

type Loader = Box<dyn FnMut() -> Result<Config, String>>;

pub struct Session {
    cwd: PathBuf,
    load: Loader,
    name: Option<String>,
    /// Kept between calls so that `eco_tasks` can reuse what it has read.
    stores: HashMap<PathBuf, TaskStore>,
}

impl Session {
    pub fn new(cwd: PathBuf, load: Loader) -> Self {
        Self {
            cwd,
            load,
            name: None,
            stores: HashMap::new(),
        }
    }

    /// Fixed once: changing it would drop the claims of this session.
    pub fn set_client(&mut self, client: &str) {
        self.name.get_or_insert_with(|| {
            let session = std::env::var("QUETZAL_SESSION_ID").ok();
            let session = session.as_deref().filter(|s| !s.is_empty());
            format!("{}-{}", identity::base(client), identity::suffix(session))
        });
    }

    pub fn name(&mut self) -> String {
        self.set_client("");
        self.name.clone().unwrap_or_default()
    }

    pub fn actor(&mut self) -> Actor {
        Actor::Agent(self.name())
    }

    pub fn world(&mut self) -> Result<World, String> {
        let config = (self.load)()?;
        Ok(World::new(config, self.cwd.clone()))
    }

    /// The task store of a folder, after checking it can be written.
    pub fn store(&mut self, scope: &Scope, world: &World) -> Result<&TaskStore, String> {
        let dir = world.tasks_dir(scope)?;
        paths::refuse_link(&dir.join(LOCK_FILE))?;
        Ok(self
            .stores
            .entry(dir)
            .or_insert_with_key(|dir| TaskStore::open(dir)))
    }
}

/// A mounted project.
#[derive(Debug, Clone)]
pub struct Project {
    pub name: String,
    /// Where its tasks and plans live: the main project for a worktree.
    pub dir: PathBuf,
    /// The folder as mounted.
    pub mounted: PathBuf,
}

impl Project {
    pub fn id(&self) -> Option<String> {
        let file = eco_project::read(&self.dir).ok().flatten()?;
        Some(file.id.as_str().to_string())
    }

    /// Gives the project its identity the first time something is written for it. A broken
    /// `project.json` is left as it is and does not stop the write.
    pub fn ensure_id(&self) {
        // Not for a subfolder of a repository: the file would land outside the mounted folder.
        // `eco_project` opens its lock through links.
        let lock = self.dir.join(".selachi/project.lock");
        if main_project_root(&self.dir) == self.dir && paths::refuse_link(&lock).is_ok() {
            let _ = eco_project::ensure(&self.dir, &self.name);
        }
    }
}

/// Gives a project its identity the first time something is written for it, as the server does.
pub fn ensure_project_id(dir: &Path, name: &str) {
    Project {
        name: name.to_string(),
        dir: dir.to_path_buf(),
        mounted: dir.to_path_buf(),
    }
    .ensure_id();
}

/// Where tasks and plans live.
#[derive(Debug, Clone)]
pub enum Scope {
    Personal,
    Project(Project),
}

impl Scope {
    pub fn label(&self) -> &str {
        match self {
            Self::Personal => "personal",
            Self::Project(p) => &p.name,
        }
    }
}

pub struct World {
    pub config: Config,
    pub cwd: PathBuf,
    pub projects: Vec<Project>,
    /// The project of the working directory.
    pub current: Option<Project>,
    /// The linked worktree the agent is in, when `current` is its main project.
    pub worktree: Option<PathBuf>,
}

fn mounted_folder(root: &Root) -> Option<(&str, &Path)> {
    match &root.kind {
        RootKind::ProjectDocs { name, .. } => Some((name, &root.path)),
        // `<project>/.selachi/notes`.
        RootKind::SelachiProject { name } => Some((name, root.path.parent()?.parent()?)),
        _ => None,
    }
}

impl World {
    fn new(config: Config, cwd: PathBuf) -> Self {
        let mut projects: Vec<Project> = Vec::new();
        for (name, mounted) in config.roots.iter().filter_map(mounted_folder) {
            if !mounted.is_dir() {
                continue;
            }
            // Only a linked worktree moves elsewhere; a subfolder of a repository stays.
            let dir = if mounted.join(".git").is_file() {
                main_project_root(mounted)
            } else {
                mounted.to_path_buf()
            };
            let real = paths::canonical(&dir);
            if !projects.iter().any(|p| paths::canonical(&p.dir) == real) {
                projects.push(Project {
                    name: name.to_string(),
                    dir,
                    mounted: mounted.to_path_buf(),
                });
            }
        }
        // In a worktree, the same place of the main project.
        let top = cwd.ancestors().find(|d| d.join(".git").exists());
        let main = main_project_root(&cwd);
        let (here, worktree) = match top {
            Some(top) if paths::canonical(top) != paths::canonical(&main) => {
                let rest = cwd.strip_prefix(top).unwrap_or(Path::new(""));
                (main.join(rest), Some(top.to_path_buf()))
            }
            _ => (cwd.clone(), None),
        };
        let here = paths::canonical(&here);
        let current = projects
            .iter()
            .filter(|p| here.starts_with(paths::canonical(&p.dir)))
            .max_by_key(|p| p.dir.components().count())
            .cloned();
        let worktree = worktree.filter(|_| current.is_some());
        Self {
            config,
            cwd,
            projects,
            current,
            worktree,
        }
    }

    fn names(&self) -> String {
        let mut names: Vec<&str> = self.projects.iter().map(|p| p.name.as_str()).collect();
        names.push("personal");
        names.join(", ")
    }

    /// `personal`, a project id or a project name.
    pub fn named(&self, wanted: &str) -> Result<Scope, String> {
        if wanted.eq_ignore_ascii_case("personal") {
            return Ok(Scope::Personal);
        }
        let by_id = wanted.starts_with("p-");
        let found: Vec<&Project> = self
            .projects
            .iter()
            .filter(|p| {
                p.name.to_lowercase() == wanted.to_lowercase()
                    || (by_id && p.id().as_deref() == Some(wanted))
            })
            .collect();
        match found.as_slice() {
            [one] => Ok(Scope::Project((*one).clone())),
            [] => Err(format!(
                "No hay un proyecto «{wanted}». Usa project con uno de: {}.",
                self.names()
            )),
            many => {
                let ids: Vec<String> = many
                    .iter()
                    .map(|p| format!("{} en {}", p.id().unwrap_or_default(), p.dir.display()))
                    .collect();
                Err(format!(
                    "Hay varios proyectos «{wanted}»: {}. Pide al usuario cuál.",
                    ids.join("; ")
                ))
            }
        }
    }

    /// Where something new goes.
    pub fn target(&self, project: Option<&str>) -> Result<Scope, String> {
        match (project, &self.current) {
            (Some(wanted), _) => self.named(wanted),
            (None, Some(current)) => Ok(Scope::Project(current.clone())),
            (None, None) => Err(format!(
                "Esta carpeta no es de un proyecto montado. Indica project: {}.",
                self.names()
            )),
        }
    }

    /// Every folder with tasks, the current project first.
    pub fn scopes(&self) -> Vec<Scope> {
        let current = self.current.as_ref();
        let others = self
            .projects
            .iter()
            .filter(|p| current.is_none_or(|c| c.dir != p.dir));
        current
            .into_iter()
            .chain(others)
            .map(|p| Scope::Project(p.clone()))
            .chain([Scope::Personal])
            .collect()
    }

    pub fn tasks_dir(&self, scope: &Scope) -> Result<PathBuf, String> {
        match scope {
            Scope::Personal => paths::plain_dir(&self.config.vault, &["Tareas"]),
            Scope::Project(p) => paths::plain_dir(&p.dir, &[".selachi", "notes", "tareas"]),
        }
    }

    pub fn canvases_dir(&self, scope: &Scope) -> Result<PathBuf, String> {
        match scope {
            Scope::Personal => paths::plain_dir(&self.config.vault, &["Pizarras"]),
            Scope::Project(p) => paths::plain_dir(&p.dir, &[".selachi", "notes", "pizarras"]),
        }
    }

    pub fn plans_dir(&self, scope: &Scope) -> Result<PathBuf, String> {
        match scope {
            Scope::Personal => paths::plain_dir(&self.config.vault, &["Planes"]),
            Scope::Project(p) => paths::plain_dir(&p.dir, &[".selachi", "notes", "planes"]),
        }
    }

    /// The mounted folders that do not lead, through a link, somewhere else.
    pub fn safe_roots(&self) -> Vec<Root> {
        self.config
            .roots
            .iter()
            .filter(|root| {
                let base = mounted_folder(root).map_or(root.path.as_path(), |(_, p)| p);
                !root.path.exists()
                    || paths::canonical(&root.path).starts_with(paths::canonical(base))
            })
            .filter(|root| !root.path.is_file())
            .cloned()
            .collect()
    }

    /// The index of everything an agent may read, as it is on disk now.
    pub fn index(&self) -> Result<Vault, String> {
        open(self.safe_roots())
    }
}

pub fn open(roots: Vec<Root>) -> Result<Vault, String> {
    Vault::open(roots).map_err(|e| format!("No se pudo leer la bóveda: {e}"))
}

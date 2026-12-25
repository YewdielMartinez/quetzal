//! Copying a file of the project or the vault next to a task.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};

use eco_tasks::TaskId;

use crate::paths;
use crate::session::{Scope, World};

const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// The file `text` names (relative to the working directory), if an agent may copy it.
fn source(world: &World, text: &str) -> Result<PathBuf, String> {
    let refused = || {
        format!(
            "No se puede adjuntar «{text}»: solo archivos que existan dentro de un proyecto montado \
             o de la bóveda, y no ocultos."
        )
    };
    let real = fs::canonicalize(world.cwd.join(text)).map_err(|_| refused())?;
    let bases = world
        .projects
        .iter()
        .flat_map(|p| [&p.dir, &p.mounted])
        .chain(world.worktree.as_ref())
        .chain([&world.config.vault]);
    let visible = bases
        .filter_map(|base| fs::canonicalize(base).ok())
        .any(|base| {
            real.strip_prefix(&base).is_ok_and(|rest| {
                !rest.components().any(
                    |c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')),
                )
            })
        });
    if visible && real.is_file() {
        Ok(real)
    } else {
        Err(refused())
    }
}

/// A file name usable on Windows and inside `[[...]]`.
fn safe_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !"[]#|^<>:\"/\\?*".contains(*c))
        .collect();
    let name = name.trim_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or_default();
    if eco_notes::sanitize_name(stem).is_none() {
        return "archivo".into();
    }
    name.to_string()
}

/// Copies `file` into `adjuntos/<id>/` of the task folder. Returns the copy, whether it is new and
/// the link to write. An existing file is never overwritten.
pub fn copy(
    world: &World,
    scope: &Scope,
    id: &TaskId,
    file: &str,
) -> Result<(PathBuf, bool, String), String> {
    let source = source(world, file)?;
    copy_into(&world.tasks_dir(scope)?, id, &source)
}

/// [`copy`] for a file the user picked: the same limits and the same place, without the rule
/// about where the file may come from, which is for agents.
pub fn copy_into(
    tasks: &Path,
    id: &TaskId,
    source: &Path,
) -> Result<(PathBuf, bool, String), String> {
    let shown = source.file_name().map_or_else(
        || source.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut bytes = Vec::new();
    fs::File::open(source)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("No se pudo leer «{shown}»: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("El archivo pasa de 10 MB; adjunta un vínculo o un extracto.".into());
    }
    let name = safe_name(source);
    let lower = name.to_lowercase();
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    if (lower.ends_with(".md") || lower.ends_with(".txt"))
        && text.trim_ascii_start().starts_with(b"---")
    {
        return Err(
            "No se adjuntan notas con front matter (se leerían como tareas o tableros). Usa «link» \
             con [[Nombre]]."
                .into(),
        );
    }
    let dir = paths::plain_dir(tasks, &["adjuntos", id.as_str()])?;
    fs::create_dir_all(&dir).map_err(|e| format!("No se pudo crear la carpeta: {e}"))?;
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_string(), format!(".{ext}")),
        None => (name.clone(), String::new()),
    };
    // "Tareas" in the vault, "tareas" in a project.
    let folder = tasks
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "tareas".into());
    for n in 1..100 {
        let name = if n == 1 {
            name.clone()
        } else {
            format!("{stem} ({n}){ext}")
        };
        let path = dir.join(&name);
        let link = format!("[[{folder}/adjuntos/{id}/{name}]]");
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut out) => {
                return match out.write_all(&bytes) {
                    Ok(()) => Ok((path, true, link)),
                    Err(e) => {
                        drop(out);
                        let _ = fs::remove_file(&path);
                        Err(format!("No se pudo copiar: {e}"))
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                // Attaching the same file again.
                if fs::read(&path).is_ok_and(|old| old == bytes) {
                    return Ok((path, false, link));
                }
            }
            Err(e) => return Err(format!("No se pudo copiar: {e}")),
        }
    }
    Err("Ya hay demasiados adjuntos con ese nombre.".into())
}

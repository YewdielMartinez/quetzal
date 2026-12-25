//! Keeping reads and writes inside the allowed folders.

use std::fs;
use std::path::{Path, PathBuf};

/// The canonical form of `path`; the part that does not exist yet is kept as written.
pub fn canonical(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            return match path.strip_prefix(ancestor) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_path_buf()
}

fn is_link(path: &Path) -> bool {
    // True for junctions too.
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// `base/parts...`, refusing to go through a link or junction that a repository could plant.
pub fn plain_dir(base: &Path, parts: &[&str]) -> Result<PathBuf, String> {
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
        refuse_link(&path)?;
    }
    Ok(path)
}

pub fn refuse_link(path: &Path) -> Result<(), String> {
    if is_link(path) {
        return Err(format!(
            "«{}» es un enlace o unión a otra carpeta: Quetzal no escribe a través de él. \
             Pide al usuario que lo revise.",
            path.display()
        ));
    }
    Ok(())
}

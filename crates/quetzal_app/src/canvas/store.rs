//! The board files: finding, creating, renaming, recycling and writing them. Everything here
//! touches the disk, so it runs off the UI thread (closing the window is the exception).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use eco_canvas::store::{self as file, Snapshot};
use eco_canvas::{CanvasError, Scene};

pub const EXTENSION: &str = "excalidraw";
/// The folder of the vault.
pub const VAULT_FOLDER: &str = "Pizarras";
/// The folder under a project's notes.
pub const PROJECT_FOLDER: &str = "pizarras";
/// Deeper folders of a boards folder are not read.
const DEPTH: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub name: String,
    /// "Personal" or the project.
    pub place: String,
}

/// The boards under each `(place, folder)`, by name. A folder that does not exist has none.
pub fn list(places: &[(String, PathBuf)]) -> Vec<Row> {
    fn walk(dir: &Path, place: &str, depth: usize, out: &mut Vec<Row>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth > 1 {
                walk(&path, place, depth - 1, out);
            } else if kind.is_file() && is_board(&path) {
                out.push(Row {
                    name: name_of(&path),
                    place: place.to_string(),
                    path,
                });
            }
        }
    }
    let mut out = Vec::new();
    for (place, folder) in places {
        walk(folder, place, DEPTH, &mut out);
    }
    out.sort_by_cached_key(|r| (r.name.to_lowercase(), r.place.to_lowercase()));
    out
}

pub fn is_board(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION))
}

pub fn name_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A name that is one file name, on Windows too.
pub fn valid_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let bad = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    if name.is_empty() || name.chars().any(bad) || name.starts_with('.') || name.ends_with('.') {
        return Err("Ese nombre no vale para un archivo".into());
    }
    if name.chars().count() > 120 {
        return Err("El nombre es demasiado largo".into());
    }
    Ok(name)
}

/// A new empty board; never over an existing one.
pub fn create(folder: &Path, name: &str) -> Result<PathBuf, String> {
    let name = valid_name(name)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(format!("{name}.{EXTENSION}"));
    match file::create(&path, &Scene::new()) {
        Ok(_) => Ok(path),
        Err(CanvasError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists => {
            Err(format!("Ya existe una pizarra «{name}»"))
        }
        Err(e) => Err(e.to_string()),
    }
}

pub fn rename(path: &Path, name: &str) -> Result<PathBuf, String> {
    let name = valid_name(name)?;
    let to = path.with_file_name(format!("{name}.{EXTENSION}"));
    if to == path {
        return Ok(to);
    }
    // Windows would replace the other file; a change of case only is the same one.
    let same = to.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
    if !same && to.exists() {
        return Err(format!("Ya existe una pizarra «{name}»"));
    }
    std::fs::rename(path, &to).map_err(|e| e.to_string())?;
    Ok(to)
}

/// Sends a file to the recycle bin.
#[cfg(windows)]
pub fn recycle(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
    };

    let full = std::path::absolute(path)?;
    if !full.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    // The list ends with an empty name: two zeros.
    let from: Vec<u16> = full.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING;
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: flags as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `from` outlives the call and ends in two zeros; the other pointers may be null.
    let code = unsafe { SHFileOperationW(&mut operation) };
    if code == 0 && operation.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "no se pudo mover a la papelera (código {code})"
        )))
    }
}

#[cfg(not(windows))]
pub fn recycle(_: &Path) -> io::Result<()> {
    Err(io::Error::other("no hay papelera en este sistema"))
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteError {
    /// Someone else wrote the file.
    Changed,
    Other(String),
}

impl From<CanvasError> for WriteError {
    fn from(e: CanvasError) -> Self {
        match e {
            CanvasError::Changed => Self::Changed,
            e => Self::Other(e.to_string()),
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[derive(Clone)]
struct Seen {
    snapshot: Snapshot,
    /// The editor revision the file holds.
    revision: u64,
    stamp: Stamp,
}

/// A board that was read: the only way to write it back. Writes are one at a time, and an older
/// revision never follows a newer one.
pub struct Disk {
    pub path: PathBuf,
    seen: Mutex<Seen>,
}

impl Disk {
    pub fn open(path: &Path) -> Result<(Scene, Disk), String> {
        // Taken first: a write in between shows up as a change later.
        let stamp = stamp(path);
        let (scene, snapshot) = file::load(path).map_err(|e| e.to_string())?;
        let disk = Disk {
            path: path.to_path_buf(),
            seen: Mutex::new(Seen {
                snapshot,
                revision: 0,
                stamp,
            }),
        };
        Ok((scene, disk))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, seen: &mut Seen, scene: &Scene, revision: u64) -> Result<(), WriteError> {
        seen.snapshot = file::save(&self.path, &seen.snapshot, scene)?;
        seen.revision = revision;
        seen.stamp = stamp(&self.path);
        Ok(())
    }

    pub fn write(&self, scene: &Scene, revision: u64) -> Result<(), WriteError> {
        let mut seen = self.lock();
        if revision <= seen.revision {
            return Ok(());
        }
        self.save(&mut seen, scene, revision)
    }

    /// "Keep mine": writes over what the file holds now. A file that cannot be read stays.
    pub fn overwrite(&self, scene: &Scene, revision: u64) -> Result<(), WriteError> {
        let mut seen = self.lock();
        match file::load(&self.path) {
            Ok((_, snapshot)) => seen.snapshot = snapshot,
            Err(CanvasError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                seen.snapshot = file::create(&self.path, scene)?;
                seen.revision = revision;
                seen.stamp = stamp(&self.path);
                return Ok(());
            }
            Err(e) => return Err(WriteError::Other(e.to_string())),
        }
        self.save(&mut seen, scene, revision)
    }

    /// Whether the file is not the one last read or written.
    pub fn moved(&self) -> bool {
        stamp(&self.path) != self.lock().stamp
    }

    /// The same file under its new name.
    pub fn renamed(&self, path: PathBuf) -> Disk {
        Disk {
            path,
            seen: Mutex::new(self.lock().clone()),
        }
    }
}

/// Writes `scene` next to `path`, for changes that cannot go into it.
pub fn keep_copy(path: &Path, scene: &Scene) -> Result<PathBuf, String> {
    let stem = name_of(path);
    let mut failure = String::new();
    for n in 1..100 {
        let number = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let copy = path.with_file_name(format!("{stem} (sin guardar){number}.{EXTENSION}"));
        match file::create(&copy, scene) {
            Ok(_) => return Ok(copy),
            Err(e) => failure = e.to_string(),
        }
    }
    Err(failure)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_list_rename_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(VAULT_FOLDER);
        let a = create(&folder, " Alfa ").unwrap();
        assert!(create(&folder, "Alfa").is_err());
        let b = create(&folder.join("sub"), "beta").unwrap();
        std::fs::write(folder.join("nota.md"), "x").unwrap();
        // The lock `eco_canvas` saves with.
        std::fs::write(folder.join(".eco_canvas.lock"), "").unwrap();
        let places = [("Personal".to_string(), folder.clone())];
        let names: Vec<String> = list(&places).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["Alfa", "beta"]);
        let gamma = rename(&a, "Gamma").unwrap();
        assert!(!a.exists() && gamma.exists());
        std::fs::copy(&b, folder.join("Delta.excalidraw")).unwrap();
        assert!(rename(&gamma, "Delta").is_err());
        assert!(gamma.exists());
        for bad in ["", "a/b", "..", "x:y", "fin."] {
            assert!(valid_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_damaged_file_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("roto.excalidraw");
        std::fs::write(&path, "{ no").unwrap();
        assert!(Disk::open(&path).is_err());
        let good = create(dir.path(), "bien").unwrap();
        let (scene, disk) = Disk::open(&good).unwrap();
        std::fs::write(&good, "{ no").unwrap();
        assert_eq!(disk.write(&scene, 1), Err(WriteError::Changed));
        assert!(matches!(
            disk.overwrite(&scene, 1),
            Err(WriteError::Other(_))
        ));
        assert_eq!(std::fs::read_to_string(&good).unwrap(), "{ no");
    }

    #[test]
    fn conflicts_are_reported_and_resolved_only_on_request() {
        let dir = tempfile::tempdir().unwrap();
        let path = create(dir.path(), "a").unwrap();
        let (scene, disk) = Disk::open(&path).unwrap();
        assert!(!disk.moved());
        let other = scene.to_json().replace("#ffffff", "#000000");
        std::fs::write(&path, &other).unwrap();
        assert_eq!(disk.write(&scene, 1), Err(WriteError::Changed));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        let copy = keep_copy(&path, &scene).unwrap();
        assert!(copy.ends_with("a (sin guardar).excalidraw"));
        disk.overwrite(&scene, 1).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), scene.to_json());
        // An older revision arriving late is not written.
        std::fs::write(&path, &other).unwrap();
        assert_eq!(disk.write(&scene, 1), Ok(()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), other);
        std::fs::remove_file(&path).unwrap();
        disk.overwrite(&scene, 2).unwrap();
        assert!(path.exists());
    }
}

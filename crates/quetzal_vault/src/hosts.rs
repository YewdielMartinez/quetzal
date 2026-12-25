//! Folders of the other apps of the ecosystem. Everything here is read-only, and the functions
//! that do the work take paths, so tests never touch the real `%APPDATA%`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension};

use crate::error::VaultError;
use crate::model::{Root, RootKind};

/// A project Selachi knows about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelachiProject {
    pub name: String,
    pub path: PathBuf,
}

fn open_read_only(db: &Path) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(Duration::from_secs(2))?;
    Ok(conn)
}

/// The project list of Selachi's `state.db` (table `projects`), in Selachi's order: pinned, then
/// most recently opened. A missing file is an empty list.
pub fn parse_selachi_projects(state_db: &Path) -> Result<Vec<SelachiProject>, VaultError> {
    if !state_db.is_file() {
        return Ok(Vec::new());
    }
    let conn = open_read_only(state_db)?;
    let mut statement = conn.prepare(
        "SELECT name, path FROM projects
         ORDER BY pinned DESC, last_opened IS NULL, last_opened DESC, name COLLATE NOCASE",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(SelachiProject {
            name: row.get(0)?,
            path: PathBuf::from(row.get::<_, String>(1)?),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A root per project folder that still exists, at `<project>/.selachi/notes` (which may not
/// exist yet).
pub fn selachi_project_roots(state_db: &Path) -> Result<Vec<Root>, VaultError> {
    Ok(parse_selachi_projects(state_db)?
        .into_iter()
        .filter(|p| p.path.is_dir())
        .map(|p| {
            Root::new(
                eco_notes::project_notes_dir(&p.path),
                RootKind::SelachiProject { name: p.name },
            )
        })
        .collect())
}

/// Selachi's data folder from the values of `SELACHI_DATA_DIR` and `APPDATA`.
pub fn selachi_data_dir_from(
    selachi_data_dir: Option<OsString>,
    appdata: Option<OsString>,
) -> Option<PathBuf> {
    let set = |v: &OsString| !v.is_empty();
    selachi_data_dir.filter(set).map(PathBuf::from).or_else(|| {
        appdata
            .filter(set)
            .map(|a| PathBuf::from(a).join("Selachi"))
    })
}

/// Selachi's data folder on this machine; `state.db` and `notes/` live in it.
pub fn selachi_data_dir() -> Option<PathBuf> {
    selachi_data_dir_from(
        std::env::var_os("SELACHI_DATA_DIR"),
        std::env::var_os("APPDATA"),
    )
}

/// `%APPDATA%\Dronte\dronte.db` on this machine.
pub fn default_dronte_db() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Dronte").join("dronte.db"))
}

/// Where Dronte writes notes that belong to no project: the "Carpeta de notas" preference saved
/// in `dronte.db`, else Selachi's global notes folder. (Notes of a connection linked to a project
/// go to that project's `.selachi/notes`.)
pub fn dronte_notes_dir(dronte_db: &Path, selachi_data_dir: &Path) -> PathBuf {
    saved_notes_dir(dronte_db).unwrap_or_else(|| selachi_data_dir.join("notes"))
}

fn saved_notes_dir(db: &Path) -> Option<PathBuf> {
    if !db.is_file() {
        return None;
    }
    let value: Option<String> = open_read_only(db)
        .ok()?
        .query_row(
            "SELECT value FROM settings WHERE key = 'notes_dir'",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

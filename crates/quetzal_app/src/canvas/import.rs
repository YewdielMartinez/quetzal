//! "Importar": `.excalidraw` files, PNG and SVG with a board inside, and the folder of a Kayro
//! export. Everything read is untrusted; new boards are made, nothing is replaced. Off the UI
//! thread.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use eco_canvas::store::{self as file, MAX_BYTES};
use eco_canvas::{kayro_titles, CanvasError, ImportReport};

use super::store::{self, EXTENSION};

/// A picture that carries a board may be larger than the board.
const MAX_PICTURE: u64 = 3 * MAX_BYTES;
const MAX_MANIFEST: u64 = 10 * 1024 * 1024;
const MAX_FILES: usize = 500;
/// Folders below the chosen one that are looked into.
const DEPTH: usize = 3;
/// Lines of the report.
const MAX_LINES: usize = 14;

#[derive(Debug, Default)]
pub struct Report {
    /// Name of each new board and what became of its file.
    pub imported: Vec<(String, ImportReport)>,
    /// File name and why not.
    pub failed: Vec<(String, String)>,
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Up to `limit` bytes of a plain file.
fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("no es un archivo".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("es demasiado grande".into());
    }
    Ok(bytes)
}

/// A file to import; `chosen` when the user named it rather than its folder.
struct Found {
    path: PathBuf,
    chosen: bool,
}

/// The files of a folder that may hold a board. Links are not followed.
fn walk(dir: &Path, depth: usize, out: &mut Vec<Found>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if out.len() >= MAX_FILES {
            return;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth > 1 => walk(&path, depth - 1, out),
            Ok(kind)
                if kind.is_file()
                    && [EXTENSION, "png", "svg"].contains(&extension(&path).as_str()) =>
            {
                out.push(Found {
                    path,
                    chosen: false,
                });
            }
            _ => {}
        }
    }
}

/// The card titles of the `manifest.json` next to the file, or next to its folder (Kayro keeps
/// its boards in `canvases/`).
fn titles(
    path: &Path,
    known: &mut HashMap<PathBuf, HashMap<String, String>>,
) -> HashMap<String, String> {
    let folders = path.ancestors().skip(1).take(2);
    for folder in folders {
        let found = known.entry(folder.to_path_buf()).or_insert_with(|| {
            read(&folder.join("manifest.json"), MAX_MANIFEST)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .map(|text| kayro_titles(&text))
                .unwrap_or_default()
        });
        if !found.is_empty() {
            return found.clone();
        }
    }
    HashMap::new()
}

/// A file name Windows takes, out of the name of the source.
fn board_name(path: &Path) -> String {
    let stem = store::name_of(path);
    // `board.excalidraw.png`, as Excalidraw names its pictures.
    let stem = stem.strip_suffix(".excalidraw").unwrap_or(&stem);
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*[]#^".contains(c) {
                ' '
            } else {
                c
            }
        })
        .take(100)
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    if store::valid_name(clean).is_ok() {
        clean.to_string()
    } else {
        "Pizarra importada".into()
    }
}

/// Writes a new board, numbering the name while it is taken.
fn create(folder: &Path, name: &str, scene: &eco_canvas::Scene) -> Result<String, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    for n in 1..1000 {
        let name = if n == 1 {
            name.to_string()
        } else {
            format!("{name} {n}")
        };
        match file::create(&folder.join(format!("{name}.{EXTENSION}")), scene) {
            Ok(_) => return Ok(name),
            Err(CanvasError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("ya hay demasiadas pizarras con ese nombre".into())
}

/// Imports files and folders into `folder`. A picture without a board inside is reported only
/// when the user chose it.
pub fn run(sources: &[PathBuf], folder: &Path, seed: u64) -> Report {
    let mut found = Vec::new();
    for source in sources {
        if source.is_dir() {
            walk(source, DEPTH, &mut found);
        } else {
            found.push(Found {
                path: source.clone(),
                chosen: true,
            });
        }
    }
    let mut report = Report::default();
    let mut known = HashMap::new();
    for (i, Found { path, chosen }) in found.into_iter().take(MAX_FILES).enumerate() {
        let picture = matches!(extension(&path).as_str(), "png" | "svg");
        if !picture && !store::is_board(&path) && extension(&path) != "json" {
            report
                .failed
                .push((file_name(&path), "no es una pizarra".into()));
            continue;
        }
        let limit = if picture { MAX_PICTURE } else { MAX_BYTES };
        let titles = titles(&path, &mut known);
        let imported = read(&path, limit).and_then(|bytes| {
            let imported = eco_canvas::import(&bytes, &titles, seed.wrapping_add(i as u64))
                .map_err(|e| e.to_string())?;
            let name = create(folder, &board_name(&path), &imported.scene)?;
            Ok((name, imported.report))
        });
        match imported {
            Ok(done) => report.imported.push(done),
            Err(_) if picture && !chosen => {}
            Err(why) => report.failed.push((file_name(&path), why)),
        }
    }
    report
}

fn count(n: usize, one: &str, many: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    }
}

impl Report {
    /// What the user reads afterwards.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![match self.imported.len() {
            0 => "No se importó ninguna pizarra.".to_string(),
            1 => "1 pizarra importada.".to_string(),
            n => format!("{n} pizarras importadas."),
        }];
        for (name, r) in &self.imported {
            let parts: Vec<String> = [
                count(r.elements, "elemento", "elementos"),
                count(r.cards, "tarjeta como recuadro", "tarjetas como recuadros"),
                count(r.images_missing, "imagen que falta", "imágenes que faltan"),
                count(r.dropped, "elemento ilegible", "elementos ilegibles"),
                count(r.links_dropped, "enlace quitado", "enlaces quitados"),
            ]
            .into_iter()
            .flatten()
            .collect();
            let detail = if parts.is_empty() {
                "vacía".into()
            } else {
                parts.join(", ")
            };
            out.push(format!("«{name}»: {detail}"));
        }
        for (name, why) in &self.failed {
            out.push(format!("No se importó «{name}»: {why}"));
        }
        if out.len() > MAX_LINES {
            let more = out.len() - MAX_LINES;
            out.truncate(MAX_LINES);
            out.push(format!("y {more} líneas más"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"{"type":"excalidraw","elements":[
        {"id":"a","type":"embeddable","x":0,"y":0,"width":200,"height":80,
         "link":"kayro://object/task/t1"}]}"#;

    #[test]
    fn kayro_folders_get_titles_and_nothing_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let export = dir.path().join("export");
        fs::create_dir_all(export.join("canvases")).unwrap();
        fs::write(
            export.join("manifest.json"),
            r#"{"tasks":[{"id":"t1","title":"Lanzar"}]}"#,
        )
        .unwrap();
        fs::write(export.join("canvases/plan.excalidraw"), BOARD).unwrap();
        // An attachment with no board inside, and a note: both are passed over.
        fs::write(export.join("foto.png"), b"\x89PNG\r\n\x1a\nxx").unwrap();
        fs::write(export.join("leeme.md"), "hola").unwrap();
        let into = dir.path().join("Pizarras");
        fs::create_dir_all(&into).unwrap();
        fs::write(into.join("plan.excalidraw"), "mine").unwrap();

        let report = run(std::slice::from_ref(&export), &into, 1);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let (name, r) = &report.imported[0];
        assert_eq!((name.as_str(), r.cards), ("plan 2", 1));
        assert_eq!(
            fs::read_to_string(into.join("plan.excalidraw")).unwrap(),
            "mine"
        );
        let new = fs::read_to_string(into.join("plan 2.excalidraw")).unwrap();
        assert!(new.contains("Tarea: Lanzar"));
        assert!(report.lines()[1].contains("1 tarjeta como recuadro"));
    }

    #[test]
    fn chosen_files_that_cannot_be_read_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("roto.excalidraw");
        fs::write(&bad, "{").unwrap();
        let picture = dir.path().join("foto.png");
        fs::write(&picture, b"\x89PNG\r\n\x1a\nxx").unwrap();
        let note = dir.path().join("a.md");
        fs::write(&note, "x").unwrap();
        let report = run(&[bad, picture, note], &dir.path().join("out"), 1);
        assert!(report.imported.is_empty());
        assert_eq!(report.failed.len(), 3);
        assert!(report.lines()[0].starts_with("No se importó ninguna"));
        assert_eq!(board_name(Path::new("a[1].excalidraw.png")), "a 1");
    }
}

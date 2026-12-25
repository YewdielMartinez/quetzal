//! "Importar" in the list of boards: asking for files or a Kayro folder, and the report.

use std::path::PathBuf;

use gpui::{AppContext as _, Context, PathPromptOptions};

use super::{Dialog, QuetzalApp};
use crate::canvas::import;

impl QuetzalApp {
    /// Asks for files, or for the folder of a Kayro export: Windows cannot offer both at once.
    pub fn pick_import(&mut self, folder: bool, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: !folder,
            prompt: Some("Importar".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| app.import_boards(paths, cx));
        })
        .detach();
    }

    /// New boards out of `paths`, where a new board would go.
    pub fn import_boards(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let (_, folder) = self.new_board_place();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        let work = cx.background_spawn(async move { import::run(&paths, &folder, seed) });
        cx.spawn(async move |this, cx| {
            let report = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.dialog = Some(Dialog::ImportReport(report.lines()));
                app.reload_canvases(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

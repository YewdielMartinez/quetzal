//! The vault, the mounted folders and where new notes go.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context};
use mk_ui::{Button, ButtonSize, Toggle};

use super::kit::{abbreviate, pref, Kit};
use crate::app::{Effect, QuetzalApp};

impl QuetzalApp {
    fn journal_rows(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let mut rows = Vec::new();
        if let Some(view) = &self.settings_view {
            rows.push(
                kit.row_checked(
                    "Carpeta del diario",
                    "Dentro de la bóveda. Una nota por día.",
                    view.journal_invalid
                        .then_some("Escribe una ruta relativa, sin «..»."),
                    div().w(px(240.0)).child(view.journal.clone()),
                ),
            );
        }
        let open = Toggle::new("settings-open-today", &theme)
            .on(self.settings.open_today)
            .on_change(pref(cx, Effect::Save, |s, on| s.open_today = on));
        let agents = Toggle::new("settings-journal-agents", &theme)
            .on(self.settings.journal_agents)
            .on_change(pref(cx, Effect::Save, |s, on| s.journal_agents = on));
        rows.push(kit.row(
            "Abrir en Hoy al iniciar",
            "Además de las pestañas guardadas.",
            open,
        ));
        rows.push(kit.row(
            "Los agentes pueden escribir en el diario",
            "En un archivo aparte, sin tocar tu nota.",
            agents,
        ));
        rows
    }

    pub(super) fn vault_section(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let home = dirs::home_dir();
        let shown = |p: &std::path::Path| abbreviate(p, home.as_deref());

        let change = Button::tonal("settings-vault", &theme, "Cambiar…")
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.pick_vault(cx)));
        let vault = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(kit.path(shown(&self.vault_dir)))
            .child(change);

        let mut folders: Vec<AnyElement> = Vec::new();
        for (index, folder) in self.settings.folders.iter().enumerate() {
            let path = folder.path.clone();
            let name = path
                .file_name()
                .map_or_else(|| shown(&path), |n| n.to_string_lossy().into_owned());
            let access = if folder.read_only {
                " · solo lectura"
            } else {
                ""
            };
            let remove = Button::ghost(format!("settings-unmount-{index}"), &theme, "Quitar")
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                    app.unmount_folder(&path, cx);
                }));
            folders.push(kit.row(name, format!("{}{access}", shown(&folder.path)), remove));
        }
        let add = |id: &'static str, label: &'static str, read_only: bool| {
            Button::tonal(id, &theme, label)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                    app.mount_folder(read_only, cx);
                }))
        };
        let buttons = div()
            .flex()
            .gap(px(8.0))
            .child(add("settings-mount", "Añadir…", false))
            .child(add("settings-mount-ro", "Añadir de solo lectura…", true));
        folders.push(kit.row(
            "Montar otra carpeta",
            if self.settings.folders.is_empty() {
                "No hay carpetas añadidas a mano."
            } else {
                ""
            },
            buttons,
        ));

        let disabled = if self.auto_mount {
            ""
        } else {
            " Desactivado en esta ejecución por --no-auto-mount."
        };
        let selachi = Toggle::new("settings-mount-selachi", &theme)
            .on(self.settings.auto_mount_selachi)
            .on_change(pref(cx, Effect::Mounts, |s, on| s.auto_mount_selachi = on));
        let dronte = Toggle::new("settings-mount-dronte", &theme)
            .on(self.settings.auto_mount_dronte)
            .on_change(pref(cx, Effect::Mounts, |s, on| s.auto_mount_dronte = on));

        let projects = self
            .service
            .as_ref()
            .filter(|_| self.auto_mount && self.settings.auto_mount_selachi)
            .map(|s| s.read().mounted_projects())
            .unwrap_or_default();
        let mut documentation: Vec<AnyElement> = Vec::new();
        for (index, project) in projects.into_iter().enumerate() {
            let path = project.path.clone();
            let toggle = Toggle::new(format!("settings-docs-{index}"), &theme)
                .on(self.settings.docs_on(&path))
                .on_change(pref(cx, Effect::Mounts, move |s, on| {
                    s.set_docs_on(&path, on)
                }));
            documentation.push(kit.row(project.name, shown(&project.path), toggle));
        }
        if documentation.is_empty() {
            documentation.push(kit.row(
                "Sin proyectos",
                format!("Aparecen al montar las notas de Selachi.{disabled}"),
                div(),
            ));
        }

        let task_files = Toggle::new("settings-task-files", &theme)
            .on(self.settings.show_task_files)
            .on_change(pref(cx, Effect::Tree, |s, on| s.show_task_files = on));

        let mut notes = Vec::new();
        if let Some(view) = &self.settings_view {
            notes.push(
                kit.row_checked(
                    "Carpeta para notas nuevas",
                    "Dentro de la bóveda. Vacía: junto a la nota abierta.",
                    view.folder_invalid
                        .then_some("Debe ser una ruta relativa, sin «..»."),
                    div().w(px(240.0)).child(view.folder.clone()),
                ),
            );
            notes.push(
                kit.row_checked(
                    "Nombre de la nota diaria",
                    "Usa YYYY, YY, MM y DD. Se abre con Ctrl+Shift+D.",
                    view.daily_invalid
                        .then_some("No sirve como nombre de archivo."),
                    div().w(px(240.0)).child(view.daily.clone()),
                ),
            );
        }

        vec![
            kit.group(
                "Bóveda",
                vec![
                    kit.row(
                        "Carpeta de la bóveda",
                        "Al cambiarla se vuelve a leer.",
                        vault,
                    ),
                    kit.row(
                        "Mostrar tareas en los archivos",
                        "Repite en el árbol las tareas, los tableros y sus adjuntos.",
                        task_files,
                    ),
                ],
            ),
            kit.group("Carpetas montadas", folders),
            kit.group(
                "Montaje automático",
                vec![
                    kit.row(
                        "Notas de Selachi",
                        format!("Las de cada proyecto y las globales.{disabled}"),
                        selachi,
                    ),
                    kit.row(
                        "Notas de Dronte",
                        format!("La carpeta de notas de Dronte.{disabled}"),
                        dronte,
                    ),
                ],
            ),
            kit.group("Documentación de proyectos", documentation),
            kit.group("Notas nuevas", notes),
            kit.group("Diario", self.journal_rows(kit, cx)),
        ]
    }
}

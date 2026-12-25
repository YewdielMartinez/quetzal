//! The file tree, grouped by mounted folder.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, ClickEvent, Context, IntoElement, WeakEntity,
    Window,
};
use mk_icons::{icon, Icon};
use mk_theme::Theme;
use mk_ui::context_menu::ContextMenu;
use mk_ui::menu::MenuItem;
use mk_ui::IconButton;
use quetzal_vault::{NoteKind, RootKind};

use super::{caption, frame, SIDEBAR_W};
use crate::app::QuetzalApp;
use crate::canvas::insert::DraggedFile;
use crate::icons::{self, AppIcon};
use crate::settings::Density;
use crate::tree::{FileRef, Row, RowKind, Section};

const INDENT: f32 = 14.0;
/// A row: the sidebar less the list's padding.
const ROW_W: f32 = SIDEBAR_W - 12.0;

/// What a row leaves to its name: less the indent, the padding, the chevron, the icon, the gaps
/// and the lock of a read-only root.
fn label_room(depth: usize, lock: bool) -> f32 {
    let fixed = 4.0 + 6.0 + 10.0 + 14.0 + 2.0 * 6.0;
    let lock = if lock { 11.0 + 6.0 } else { 0.0 };
    ROW_W - fixed - INDENT * depth as f32 - lock
}

fn text_width(text: &str, root: bool, theme: &Theme, window: &Window) -> f32 {
    let mut font = gpui::font(theme.typography.ui_family);
    let size = if root {
        font.weight = gpui::FontWeight::SEMIBOLD;
        theme.typography.ui_size_sm
    } else {
        theme.typography.ui_size_md
    };
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_string().into(), px(size), &[run], None);
    f32::from(line.width)
}

/// What follows the pointer while a file is dragged.
struct DragLabel {
    theme: Theme,
    icon: AppIcon,
    name: gpui::SharedString,
    /// Where in the row it was taken: the label goes by the pointer, not by the row's corner.
    grab: gpui::Point<gpui::Pixels>,
}

impl gpui::Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = self.theme.colors;
        div()
            .pl(self.grab.x + px(10.0))
            .pt(self.grab.y + px(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .max_w(px(ROW_W))
                    .rounded(px(6.0))
                    .bg(c.surface_3)
                    .text_color(c.text)
                    .font_family(self.theme.typography.ui_family)
                    .text_size(px(self.theme.typography.ui_size_sm))
                    .child(icons::icon(self.icon, 14.0, c.muted))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(self.name.clone()),
                    ),
            )
    }
}

/// A menu entry that acts on the app once the menu has closed and returned the focus.
fn menu_item(
    id: &'static str,
    label: &'static str,
    app: &WeakEntity<QuetzalApp>,
    action: impl Fn(&mut QuetzalApp, &mut Window, &mut Context<QuetzalApp>) + Clone + 'static,
) -> MenuItem {
    let app = app.clone();
    MenuItem::action(id, label).on_select(move |window, cx| {
        let (app, action) = (app.clone(), action.clone());
        window.defer(cx, move |window, cx| {
            // A failed update means the window is gone.
            let _ = app.update(cx, |app, cx| action(app, window, cx));
        });
    })
}

impl QuetzalApp {
    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let line = frame::chrome(&theme, self.settings.frame).line;
        let header = div()
            .flex_none()
            .h(px(36.0))
            .mt(px(8.0))
            .pl(px(12.0))
            .pr(px(6.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(caption(&theme, "ARCHIVOS").flex_1())
            .children(self.journal_shortcuts(cx))
            .child(
                IconButton::new("tree-new", &theme, Icon::Plus)
                    .size(26.0)
                    .icon_size(14.0)
                    .tooltip("Nueva nota (Ctrl+N)")
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.ask_new_note(None, window, cx);
                    })),
            )
            .child(
                IconButton::new("tree-mount", &theme, Icon::FolderPlus)
                    .size(26.0)
                    .icon_size(14.0)
                    .tooltip("Montar carpeta")
                    .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                        app.mount_folder(false, cx);
                    })),
            );
        let list = uniform_list(
            "tree",
            self.rows.len(),
            cx.processor(|app, range: Range<usize>, window, cx| {
                range
                    .filter_map(|ix| app.render_row(ix, window, cx))
                    .collect()
            }),
        )
        .track_scroll(self.tree_scroll.clone())
        .flex_1()
        .min_h_0()
        .px(px(6.0));
        div()
            .w(px(SIDEBAR_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .when_some(line, |d, color| d.border_r_1().border_color(color))
            .child(self.sidebar_nav(cx))
            .child(header)
            .child(if self.service.is_some() {
                list.into_any_element()
            } else {
                div()
                    .flex_1()
                    .px(px(12.0))
                    .text_color(c.muted)
                    .child("Leyendo la bóveda…")
                    .into_any_element()
            })
            .child(self.sidebar_footer(cx))
            .into_any_element()
    }

    fn render_row(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = self.theme;
        let c = theme.colors;
        let row = self.rows.get(ix)?.clone();
        let root = self.tree.roots.get(row.root)?;
        let read_only = root.read_only;
        let shown = self.shown_note();
        let active = matches!(
            &row.kind,
            RowKind::File(FileRef::Note { id, .. }) if shown == Some(id)
        );
        let is_root = row.kind == RowKind::Root;
        let row_h = match self.settings.density {
            Density::Compact => 22.0,
            Density::Normal => 26.0,
        };
        let memory = self.settings.ecosystem.highlight_memory
            && matches!(
                &row.kind,
                RowKind::File(FileRef::Note {
                    kind: NoteKind::Memory,
                    ..
                })
            );
        let tint = if active { c.accent } else { c.muted };
        // A file can be dragged to the board, with the icon of its row.
        let mut drag = None;
        let glyph: AnyElement = match &row.kind {
            RowKind::Root => {
                let which = match root.kind {
                    RootKind::Vault => AppIcon::Vault,
                    RootKind::SelachiProject { .. } => AppIcon::Project,
                    RootKind::SelachiGlobal => AppIcon::LinkSelachi,
                    RootKind::Dronte => AppIcon::LinkDronte,
                    RootKind::Manual => AppIcon::FolderMounted,
                    RootKind::ProjectDocs { .. } => AppIcon::Document,
                };
                icons::icon(which, 14.0, c.muted).into_any_element()
            }
            RowKind::Folder => match row.section {
                Some(Section::Docs) => {
                    icons::icon(AppIcon::Document, 14.0, c.muted).into_any_element()
                }
                Some(Section::Tasks) => {
                    icons::icon(AppIcon::Task, 14.0, c.muted).into_any_element()
                }
                None => icon(Icon::Folder, 14.0, c.muted).into_any_element(),
            },
            RowKind::File(FileRef::Note { kind, text, .. }) => {
                let which = match kind {
                    NoteKind::Memory => AppIcon::NoteMemory,
                    NoteKind::Task => AppIcon::Task,
                    NoteKind::Board => AppIcon::Board,
                    NoteKind::Plan => AppIcon::Plan,
                    NoteKind::Document => AppIcon::Document,
                    _ if *text => AppIcon::NoteTxt,
                    _ => AppIcon::Note,
                };
                let tint = if memory { c.warning } else { tint };
                drag = Some(which);
                icons::icon(which, 14.0, tint).into_any_element()
            }
            RowKind::File(FileRef::Attachment(_)) => {
                let icon = if crate::canvas::store::is_board(std::path::Path::new(&row.label)) {
                    AppIcon::Canvas
                } else {
                    AppIcon::Attachment
                };
                drag = Some(icon);
                icons::icon(icon, 14.0, c.muted).into_any_element()
            }
        };
        let chevron = matches!(row.kind, RowKind::Root | RowKind::Folder).then(|| {
            let name = if row.open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            icon(name, 10.0, c.muted)
        });
        let click = row.clone();
        let lock = is_root && read_only;
        let cut = text_width(&row.label, is_root, &theme, window) > label_room(row.depth, lock);
        let dragged = match (&row.kind, drag) {
            (RowKind::File(file), Some(icon)) => Some((file.clone(), icon)),
            _ => None,
        };
        let name = gpui::SharedString::from(row.label.clone());
        let selector = row.label.clone();
        let line = div()
            .id(("tree-row", ix))
            .debug_selector(move || format!("tree:{selector}"))
            // A width of its own: the menu around the row does not stretch it, and without
            // one a long name is clipped instead of ending in an ellipsis.
            .w(px(ROW_W))
            .h(px(row_h))
            .flex()
            .items_center()
            .gap(px(6.0))
            .pl(px(4.0 + INDENT * row.depth as f32))
            .pr(px(6.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .when(memory, |d| d.text_color(c.warning))
            .when(active, |d| d.bg(c.surface_3))
            .when(!active, |d| d.hover(move |s| s.bg(c.surface_2)))
            .when(is_root, |d| {
                d.font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(px(theme.typography.ui_size_sm))
            })
            .child(div().w(px(10.0)).flex_none().children(chevron))
            .child(div().flex_none().child(glyph))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(row.label.clone()),
            )
            .when(cut, |d| {
                d.tooltip(mk_ui::Tooltip::text(&theme, row.label.clone()))
            })
            .when(lock, |d| d.child(icon(Icon::Lock, 11.0, c.muted)))
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                app.click_row(&click, window, cx);
            }))
            .when_some(dragged, |d, (file, icon)| {
                d.on_drag(DraggedFile(file), move |_, grab, _, cx| {
                    let name = name.clone();
                    cx.new(|_| DragLabel {
                        theme,
                        icon,
                        name,
                        grab,
                    })
                })
            });
        let items = self.row_menu(&row, cx);
        Some(
            ContextMenu::new(gpui::SharedString::from(format!("ctx-{}", row.key)), &theme)
                .items(items)
                .target(line)
                .into_any_element(),
        )
    }

    fn click_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        match &row.kind {
            RowKind::Root | RowKind::Folder => self.toggle_folder(&row.key, cx),
            RowKind::File(FileRef::Note { id, .. }) => self.open_note(id, window, cx),
            RowKind::File(FileRef::Attachment(path)) if crate::canvas::store::is_board(path) => {
                self.open_canvas(path.clone(), window, cx);
            }
            RowKind::File(FileRef::Attachment(path)) => cx.open_with_system(path),
        }
    }

    fn row_menu(&self, row: &Row, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(root) = self.tree.roots.get(row.root) else {
            return Vec::new();
        };
        let app = cx.weak_entity();
        let at = (row.root, row.folder.clone());
        let mut items = vec![
            menu_item("new", "Nueva nota", &app, move |app, window, cx| {
                app.ask_new_note(Some(at.clone()), window, cx);
            })
            .icon(Icon::Plus)
            .disabled(root.read_only),
        ];
        if let RowKind::File(FileRef::Note { id, .. }) = &row.kind {
            let (rename, delete) = (id.clone(), id.clone());
            items.push(
                menu_item("rename", "Renombrar", &app, move |app, window, cx| {
                    app.ask_rename(rename.clone(), window, cx);
                })
                .icon(Icon::Edit)
                .disabled(root.read_only),
            );
            items.push(
                menu_item("delete", "Eliminar", &app, move |app, _, cx| {
                    app.ask_delete(delete.clone(), cx);
                })
                .icon(Icon::Trash)
                .danger(true)
                .disabled(root.read_only),
            );
        }
        if row.kind == RowKind::Root && root.kind == RootKind::Manual {
            let path = root.path.clone();
            items.push(
                menu_item("unmount", "Desmontar carpeta", &app, move |app, _, cx| {
                    app.unmount_folder(&path, cx);
                })
                .icon(Icon::FolderMinus),
            );
        }
        items
    }
}

//! The context menu of elements and of the empty board.

use eco_canvas::{Align, Axis, Layer};
use gpui::{div, prelude::*, AnyElement, Context, IntoElement, MouseDownEvent, WeakEntity, Window};
use mk_ui::{ContextMenu, MenuDensity, MenuItem};

use super::actions::Action;
use super::input::point_of;
use super::interact::HIT_PX;
use super::props::Props;
use super::tool::Tool;
use super::CanvasView;

/// One entry: its id, label, shortcut and action; `None` is a separator.
pub type Entry = Option<(&'static str, &'static str, &'static str, Action)>;

/// The label, shortcut and id of each action, shared by the menu and the panel's tooltips.
pub fn describe(
    action: Action,
    props: Option<&Props>,
) -> (&'static str, &'static str, &'static str) {
    let locked = props.is_some_and(|p| p.locked);
    match action {
        Action::Cut => ("cut", "Cortar", "Ctrl+X"),
        Action::Copy => ("copy", "Copiar", "Ctrl+C"),
        Action::Paste => ("paste", "Pegar", "Ctrl+V"),
        Action::Duplicate => ("duplicate", "Duplicar", "Ctrl+D"),
        Action::Delete => ("delete", "Eliminar", "Supr"),
        Action::Order(Layer::Front) => ("front", "Traer al frente", "Ctrl+Mayús+↑"),
        Action::Order(Layer::Forward) => ("forward", "Subir una capa", "Ctrl+↑"),
        Action::Order(Layer::Backward) => ("backward", "Bajar una capa", "Ctrl+↓"),
        Action::Order(Layer::Back) => ("back", "Enviar al fondo", "Ctrl+Mayús+↓"),
        Action::Group => ("group", "Agrupar", "Ctrl+G"),
        Action::Ungroup => ("ungroup", "Desagrupar", "Ctrl+Mayús+G"),
        Action::ToggleLock if locked => ("lock", "Desbloquear", "Ctrl+Mayús+L"),
        Action::ToggleLock => ("lock", "Bloquear", "Ctrl+Mayús+L"),
        Action::Flip(Axis::Horizontal) => ("flip-h", "Voltear en horizontal", "Mayús+H"),
        Action::Flip(Axis::Vertical) => ("flip-v", "Voltear en vertical", "Mayús+V"),
        Action::Align(Align::Left) => ("align-left", "Alinear a la izquierda", ""),
        Action::Align(Align::Center) => ("align-center", "Centrar en horizontal", ""),
        Action::Align(Align::Right) => ("align-right", "Alinear a la derecha", ""),
        Action::Align(Align::Top) => ("align-top", "Alinear arriba", ""),
        Action::Align(Align::Middle) => ("align-middle", "Centrar en vertical", ""),
        Action::Align(Align::Bottom) => ("align-bottom", "Alinear abajo", ""),
        Action::Distribute(Axis::Horizontal) => ("distribute-h", "Distribuir en horizontal", ""),
        Action::Distribute(Axis::Vertical) => ("distribute-v", "Distribuir en vertical", ""),
        Action::SelectAll => ("select-all", "Seleccionar todo", "Ctrl+A"),
        Action::FitAll => ("fit", "Ver todo", ""),
        Action::Grid => ("grid", "Cuadrícula", "Ctrl+'"),
        Action::Guides => ("guides", "Guías al alinear", ""),
        Action::ConvertToTasks => ("convert-to-tasks", "Convertir en tareas", ""),
        Action::OpenLink => ("open-link", "Abrir enlace", "Ctrl+Clic"),
        Action::AddLink => ("add-link", "Agregar enlace", ""),
        Action::RemoveLink => ("remove-link", "Quitar enlace", ""),
        Action::InsertImage => ("insert-image", "Insertar imagen…", "9"),
        Action::Export => ("export", "Exportar…", ""),
        Action::CopyImage => ("copy-image", "Copiar como imagen", ""),
    }
}

impl CanvasView {
    /// The right button: what is under it becomes the selection, locked or not.
    pub(super) fn context_press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal || self.board.is_none() {
            return;
        }
        window.focus(&self.focus);
        self.settle(cx);
        self.flyout = None;
        let at = point_of(event.position);
        let world = self.to_world(at);
        let tolerance = HIT_PX / self.camera.zoom;
        let Some(scene) = self.editor().map(|e| e.scene()) else {
            return;
        };
        match scene.hit(world, tolerance).cloned() {
            Some(id) => {
                if !self.ui.selection().contains(&id) {
                    let members = scene.group_members(&id);
                    self.ui.select(members);
                }
            }
            None => self.ui.select(Vec::new()),
        }
        self.ui.choose(Tool::Select, false);
        self.menu_at = Some(at);
        self.menu.open_at(event.position, window);
        cx.notify();
    }

    /// What the menu offers for the selection, or for the empty board.
    pub fn menu_entries(&self) -> Vec<Entry> {
        let props = self.properties().filter(|p| p.units > 0);
        let entry = |action| {
            let (id, label, keys) = describe(action, props.as_ref());
            Some((id, label, keys, action))
        };
        let actions: Vec<Option<Action>> = match &props {
            Some(p) if p.locked => vec![Some(Action::ToggleLock), Some(Action::Copy)],
            Some(p) => {
                let mut all = vec![
                    Some(Action::Cut),
                    Some(Action::Copy),
                    Some(Action::Paste),
                    Some(Action::Duplicate),
                    Some(Action::CopyImage),
                    None,
                    Some(Action::Order(Layer::Front)),
                    Some(Action::Order(Layer::Forward)),
                    Some(Action::Order(Layer::Backward)),
                    Some(Action::Order(Layer::Back)),
                    None,
                ];
                if p.units > 1 {
                    all.push(Some(Action::Group));
                }
                if p.grouped {
                    all.push(Some(Action::Ungroup));
                }
                all.extend([
                    Some(Action::ToggleLock),
                    Some(Action::Flip(Axis::Horizontal)),
                    Some(Action::Flip(Axis::Vertical)),
                    None,
                    Some(Action::Delete),
                ]);
                all
            }
            None => vec![
                Some(Action::Paste),
                Some(Action::InsertImage),
                Some(Action::Export),
                Some(Action::CopyImage),
                None,
                Some(Action::SelectAll),
                Some(Action::FitAll),
                None,
                Some(Action::Grid),
                Some(Action::Guides),
            ],
        };
        let mut actions = actions;
        if props.as_ref().is_some_and(|p| !p.locked) && self.convertible() {
            actions.splice(0..0, [Some(Action::ConvertToTasks), None]);
        }
        // The link of the one thing selected, first.
        if let Some((_, written, card)) = self.selected_holder().filter(|_| props.is_some()) {
            let locked = props.as_ref().is_some_and(|p| p.locked);
            let opens = self.selected_link().is_some();
            let mut links = Vec::new();
            if opens {
                links.push(Some(Action::OpenLink));
            }
            // A card without its link would stop being one.
            if !locked && !card {
                if written.is_none() {
                    links.push(Some(Action::AddLink));
                } else {
                    links.push(Some(Action::RemoveLink));
                }
            }
            if !links.is_empty() {
                links.push(None);
                actions.splice(0..0, links);
            }
        }
        actions.into_iter().map(|a| a.and_then(entry)).collect()
    }

    pub(super) fn context_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let weak: WeakEntity<Self> = cx.weak_entity();
        let entries = if self.menu_at.is_some() {
            self.menu_entries()
        } else {
            Vec::new()
        };
        let items = entries.into_iter().map(|entry| {
            let Some((id, label, keys, action)) = entry else {
                return MenuItem::separator();
            };
            let weak = weak.clone();
            let mut item = MenuItem::action(id, label).on_select(move |window, cx| {
                // A failed update means the window is gone.
                let _ = weak.update(cx, |view, cx| {
                    window.focus(&view.focus);
                    view.run_action(action, window, cx);
                    view.menu_at = None;
                });
            });
            if !keys.is_empty() {
                item = item.shortcut(keys);
            }
            match action {
                Action::Grid => item.checked(self.prefs.grid),
                Action::Guides => item.checked(self.prefs.guides),
                Action::Delete => item.danger(true),
                _ => item,
            }
        });
        // motion-kit paints menus with 78 % of this colour; over a drawing they must be opaque to
        // be read.
        let mut theme = self.theme;
        theme.colors.surface_3.a /= 0.78;
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(
                ContextMenu::new("canvas-menu", &theme)
                    .handle(&self.menu)
                    .density(MenuDensity::Compact)
                    .max_height(520.0)
                    .items(items)
                    .target(div()),
            )
            .into_any_element()
    }
}

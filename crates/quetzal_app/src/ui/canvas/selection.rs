//! The part of the panel that only a selection has: layers, alignment and actions.

use eco_canvas::{Align, Axis, Layer};
use gpui::{prelude::*, AnyElement, ClickEvent, Context};
use mk_icons::Icon;

use super::properties::Face;
use crate::canvas::actions::Action;
use crate::canvas::menu::describe;
use crate::canvas::props::Props;
use crate::canvas::CanvasView;
use crate::icons::AppIcon;

#[derive(Clone, Copy)]
enum AppIconOr {
    App(AppIcon),
    Mk(Icon),
}

impl CanvasView {
    fn act_cell(
        &self,
        action: Action,
        face: AppIconOr,
        props: &Props,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, label, keys) = describe(action, Some(props));
        let tooltip = if keys.is_empty() {
            label.to_string()
        } else {
            format!("{label} ({keys})")
        };
        let face = match face {
            AppIconOr::App(icon) => Face::Icon(icon),
            AppIconOr::Mk(icon) => Face::Mk(icon),
        };
        self.cell(format!("act-{id}"), face, tooltip, false)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                view.run_action(action, window, cx);
            }))
            .into_any_element()
    }

    /// Layers, alignment and actions: only with something selected.
    pub(super) fn selection_sections(
        &self,
        props: &Props,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use AppIconOr::{App, Mk};
        let mut out = Vec::new();
        let row = |view: &Self, list: &[(Action, AppIconOr)], cx: &mut Context<Self>| {
            list.iter()
                .map(|&(action, face)| view.act_cell(action, face, props, cx))
                .collect::<Vec<_>>()
        };
        if !props.locked {
            let layers = [
                (Action::Order(Layer::Back), App(AppIcon::LayerBack)),
                (Action::Order(Layer::Backward), App(AppIcon::LayerBackward)),
                (Action::Order(Layer::Forward), App(AppIcon::LayerForward)),
                (Action::Order(Layer::Front), App(AppIcon::LayerFront)),
            ];
            let cells = row(self, &layers, cx);
            out.push(self.section("section-layers", "Capas", cells));
        }
        if props.units >= 2 && !props.locked {
            let mut list = vec![
                (Action::Align(Align::Left), App(AppIcon::AlignLeft)),
                (Action::Align(Align::Center), App(AppIcon::AlignCenter)),
                (Action::Align(Align::Right), App(AppIcon::AlignRight)),
                (Action::Align(Align::Top), App(AppIcon::AlignTop)),
                (Action::Align(Align::Middle), App(AppIcon::AlignMiddle)),
                (Action::Align(Align::Bottom), App(AppIcon::AlignBottom)),
            ];
            if props.units >= 3 {
                list.extend([
                    (
                        Action::Distribute(Axis::Horizontal),
                        App(AppIcon::DistributeHorizontal),
                    ),
                    (
                        Action::Distribute(Axis::Vertical),
                        App(AppIcon::DistributeVertical),
                    ),
                ]);
            }
            let cells = row(self, &list, cx);
            out.push(self.section("section-arrange", "Alinear", cells));
        }
        let lock = if props.locked {
            App(AppIcon::Unlock)
        } else {
            Mk(Icon::Lock)
        };
        let mut list = Vec::new();
        if !props.locked && self.convertible() {
            list.push((Action::ConvertToTasks, App(AppIcon::ConvertToTasks)));
        }
        if props.locked {
            list.push((Action::ToggleLock, lock));
        } else {
            list.extend([
                (Action::Duplicate, App(AppIcon::Duplicate)),
                (Action::Delete, Mk(Icon::Trash)),
            ]);
            if props.units >= 2 {
                list.push((Action::Group, App(AppIcon::Group)));
            }
            if props.grouped {
                list.push((Action::Ungroup, App(AppIcon::Ungroup)));
            }
            list.extend([
                (Action::ToggleLock, lock),
                (Action::Flip(Axis::Horizontal), App(AppIcon::FlipHorizontal)),
                (Action::Flip(Axis::Vertical), App(AppIcon::FlipVertical)),
            ]);
        }
        let cells = row(self, &list, cx);
        out.push(self.section("section-actions", "Acciones", cells));
        out
    }
}

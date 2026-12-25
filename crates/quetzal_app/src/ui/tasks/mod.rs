//! The task views in the middle column: the header, the board, the lists, the open task and the
//! board's settings.

mod board;
mod chips;
mod detail;
mod header;
mod header_layout;
mod list;
mod properties;
mod sections;
mod settings;
mod subtasks;

use eco_tasks::{GroupBy, Tone};
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, Hsla, IntoElement, Rgba,
    SharedString, WeakEntity, Window,
};
use mk_theme::Theme;
use mk_ui::menu::MenuItem;
use mk_ui::{Button, ButtonSize, Menu};

use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::TaskView;

pub(super) use chips::neutral;

/// An icon and a short text, as cards and rows show a property.
pub(super) fn fact(which: AppIcon, text: impl Into<SharedString>, color: Hsla) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.0))
        .text_color(color)
        .child(icons::icon(which, 11.0, color))
        .child(text.into())
}

pub(super) fn priority_color(theme: &Theme, priority: eco_tasks::Priority) -> Hsla {
    use eco_tasks::Priority as P;
    let c = theme.colors;
    match priority {
        P::Urgent => c.error.into(),
        P::High => c.warning.into(),
        P::Medium => c.info.into(),
        P::Low => c.muted.into(),
    }
}

pub(super) fn group_label(group: GroupBy) -> &'static str {
    match group {
        GroupBy::Status => "Estado",
        GroupBy::Priority => "Prioridad",
        GroupBy::Plan => "Plan",
        GroupBy::Tag => "Etiqueta",
    }
}

pub(super) fn tone_color(theme: &Theme, tone: Tone) -> Rgba {
    let c = theme.colors;
    match tone {
        Tone::Neutral => c.muted,
        Tone::Accent => c.accent,
        Tone::Info => c.info,
        Tone::Success => c.success,
        Tone::Warning => c.warning,
        Tone::Error => c.error,
    }
}

/// A menu entry that acts on the app once the menu has closed.
pub(super) fn choice(
    app: &WeakEntity<QuetzalApp>,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    checked: bool,
    action: impl Fn(&mut QuetzalApp, &mut Window, &mut Context<QuetzalApp>) + Clone + 'static,
) -> MenuItem {
    let app = app.clone();
    MenuItem::action(id, label)
        .checked(checked)
        .on_select(move |window, cx| {
            let (app, action) = (app.clone(), action.clone());
            window.defer(cx, move |window, cx| {
                // A failed update means the window is gone.
                let _ = app.update(cx, |app, cx| {
                    app.close_task_menu(cx);
                    action(app, window, cx);
                });
            });
        })
}

impl QuetzalApp {
    /// A button that opens a menu of choices.
    pub(super) fn task_menu(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) -> Menu {
        let theme = chips::neutral(self.theme);
        let trigger = Button::secondary(SharedString::from(format!("{id}-button")), &theme, label)
            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                app.toggle_task_menu(id, cx);
            }));
        self.menu_on(id, trigger, items, cx)
    }

    /// The menu `id` under its own trigger, which toggles it.
    pub(super) fn menu_on(
        &self,
        id: impl Into<SharedString>,
        trigger: impl IntoElement,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) -> Menu {
        let theme = chips::neutral(self.theme);
        let id: SharedString = id.into();
        let open = self.tasks.menu.as_ref().is_some_and(|m| m == &id);
        let app = cx.weak_entity();
        Menu::new(id, &theme)
            .max_height(420.0)
            .open(open)
            .on_dismiss(move |_, cx| {
                let _ = app.update(cx, |app, cx| app.close_task_menu(cx));
            })
            .trigger(trigger)
            .items(if open { items } else { Vec::new() })
    }

    pub(super) fn render_tasks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let area = div().flex_1().min_h_0().min_w_0().flex().flex_col();
        if self.tasks.form.is_some() {
            return area.child(self.render_board_form(cx)).into_any_element();
        }
        if self.tasks.detail.is_some() {
            return area
                .child(self.render_detail(window, cx))
                .into_any_element();
        }
        let header = self.task_header(self.center_width(window), cx);
        let body = if !self.tasks.loaded {
            self.centered("Cargando tareas…", None)
        } else {
            match self.settings.tasks.view {
                TaskView::Board => self.render_board(cx),
                TaskView::List | TaskView::Mine => self.render_task_list(window, cx),
            }
        };
        area.child(header)
            .children(self.quick_add_bar(cx))
            .children(self.problems_line())
            .child(body)
            .into_any_element()
    }

    pub(super) fn centered(&self, text: &'static str, action: Option<AnyElement>) -> AnyElement {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .text_color(self.theme.colors.muted)
            .child(text)
            .children(action)
            .into_any_element()
    }

    fn quick_add_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = chips::neutral(self.theme);
        let c = theme.colors;
        let quick = self.tasks.quick.as_ref()?;
        let column = self
            .tasks
            .layout
            .columns
            .iter()
            .find(|c| c.id == quick.column)
            .map_or_else(|| quick.column.clone(), |col| col.title.clone());
        Some(
            div()
                .flex_none()
                .mx(px(16.0))
                .mb(px(8.0))
                .p(px(8.0))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .rounded(px(8.0))
                .bg(c.surface_2)
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("Nueva tarea en {column}")),
                )
                .child(div().flex_1().min_w(px(200.0)).child(quick.field.clone()))
                .child(
                    Button::secondary("quick-add", &theme, "Añadir")
                        .size(ButtonSize::Sm)
                        .on_click(
                            cx.listener(|app, _: &ClickEvent, _, cx| app.confirm_quick_add(cx)),
                        ),
                )
                .child(
                    Button::ghost("quick-cancel", &theme, "Cerrar")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.cancel_quick_add(window, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    fn problems_line(&self) -> Option<AnyElement> {
        let c = self.theme.colors;
        let first = self.tasks.data.problems.first()?;
        let count = self.tasks.data.problems.len();
        let name = first
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let text = if count == 1 {
            format!("No se puede leer «{name}»: {}", first.reason)
        } else {
            format!(
                "{count} archivos de tareas no se pueden leer. «{name}»: {}",
                first.reason
            )
        };
        Some(
            div()
                .flex_none()
                .mx(px(16.0))
                .mb(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_color(c.warning)
                .child(icons::icon(AppIcon::TaskBlocked, 12.0, c.warning))
                .child(div().min_w_0().child(text))
                .into_any_element(),
        )
    }
}

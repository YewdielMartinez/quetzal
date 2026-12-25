//! The diary on screen: the way to a day (sidebar, note header, calendar), the day panel and
//! the page of a day without a note.

use eco_journal::{Day, Section as AgentSection};
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
    Window,
};
use mk_icons::{icon, Icon, Rotation};
use mk_ui::dates::{month_name, month_weeks, Date, WEEKDAY_NAMES_NARROW_ES};
use mk_ui::{Button, ButtonSize, IconButton, ScrollArea};
use mk_ui::{Placement, Popover};

use super::caption;
use crate::app::{day_label, system_day, CalendarFrom, DayData, DayRow, GitError, QuetzalApp};
use crate::icons::{self, AppIcon};

const CELL: f32 = 30.0;
const PADDING: f32 = 12.0;

/// A small square button with an icon that may be turned.
fn arrow(
    app: &QuetzalApp,
    id: &'static str,
    rotation: Rotation,
    on_click: impl Fn(&mut QuetzalApp, &mut Window, &mut Context<QuetzalApp>) + 'static,
    cx: &mut Context<QuetzalApp>,
) -> AnyElement {
    let c = app.theme.colors;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .size(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.bg(c.surface_3))
        .child(Icon::ChevronRight.rotate(rotation).svg(11.0, c.muted))
        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| on_click(app, window, cx)))
        .into_any_element()
}

/// The date in words, clickable.
fn date_button(
    app: &QuetzalApp,
    day: Day,
    cx: &mut Context<QuetzalApp>,
) -> gpui::Stateful<gpui::Div> {
    let c = app.theme.colors;
    div()
        .id("journal-date")
        .debug_selector(|| "journal-date".into())
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(move |s| s.bg(c.surface_3))
        .child(icon(Icon::Calendar, 12.0, c.muted))
        .child(
            div()
                .text_size(px(app.theme.typography.ui_size_sm))
                .child(day_label(day)),
        )
        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
            app.toggle_calendar(CalendarFrom::Note, cx);
        }))
}

impl QuetzalApp {
    fn calendar_popover(
        &mut self,
        from: CalendarFrom,
        trigger: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.journal.calendar.is_some_and(|c| c.from == from);
        let grid = open.then(|| self.month_grid(cx));
        let app = cx.weak_entity();
        let (id, placement) = match from {
            CalendarFrom::Sidebar => ("journal-cal-side", Placement::BottomStart),
            CalendarFrom::Note => ("journal-cal-note", Placement::BottomEnd),
        };
        Popover::new(id, &self.theme)
            .open(open)
            .placement(placement)
            .width(CELL * 7.0 + PADDING * 2.0)
            .padding(PADDING)
            .on_dismiss(move |_, cx| {
                // A failed update means the window is gone.
                let _ = app.update(cx, |app, cx| app.close_calendar_of_days(cx));
            })
            .trigger(trigger)
            .children(grid.flatten())
            .into_any_element()
    }

    fn month_grid(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let c = theme.colors;
        let month = self.journal.calendar?.month;
        let first = Date::new(month.year().into(), month.month(), 1)?;
        let name = month_name(month.month(), "es").unwrap_or_default();
        let title = format!("{} {}", mk_ui::dates::capitalize(name), month.year());
        let header = div()
            .flex()
            .items_center()
            .child(arrow(
                self,
                "cal-prev",
                Rotation::Deg180,
                |app, _, cx| app.turn_month(false, cx),
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(theme.typography.ui_size_sm))
                    .child(title),
            )
            .child(arrow(
                self,
                "cal-next",
                Rotation::None,
                |app, _, cx| app.turn_month(true, cx),
                cx,
            ));
        let cell = || {
            div()
                .flex_none()
                .size(px(CELL))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_size(px(theme.typography.ui_size_sm))
        };
        // Monday first.
        let weekdays = div().flex().children((1..8).map(|i| {
            cell()
                .h(px(18.0))
                .text_color(c.muted)
                .text_size(px(theme.typography.ui_size_xs))
                .child(WEEKDAY_NAMES_NARROW_ES[i % 7])
        }));
        let (today, shown) = (system_day(), self.shown_day());
        let weeks = month_weeks(first, 1).into_iter().map(|week| {
            div().flex().children(week.map(|date| {
                let day = u16::try_from(date.year())
                    .ok()
                    .and_then(|y| Day::new(y, date.month(), date.day()))
                    .filter(|d| d.month() == month.month());
                let Some(day) = day else {
                    return cell().into_any_element();
                };
                let (selected, marked) = (shown == Some(day), self.journal.marked.contains(&day));
                let iso = day.iso();
                let selector = iso.clone();
                let dot = if marked {
                    let color = if selected { c.on_accent } else { c.accent };
                    Some(color)
                } else {
                    None
                };
                cell()
                    .id(SharedString::from(format!("cal-{iso}")))
                    .debug_selector(move || format!("cal-{selector}"))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if day == today {
                        c.accent.into()
                    } else {
                        gpui::transparent_black()
                    })
                    .when(selected, |d| d.bg(c.accent).text_color(c.on_accent))
                    .when(!selected, |d| d.hover(move |s| s.bg(c.surface_3)))
                    .child(div().line_height(px(16.0)).child(day.day().to_string()))
                    .child(
                        div()
                            .size(px(4.0))
                            .rounded_full()
                            .when_some(dot, |d, color| d.bg(color)),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.show_journal_day(day, window, cx);
                    }))
                    .into_any_element()
            }))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(header)
                .child(weekdays)
                .children(weeks.collect::<Vec<_>>())
                .into_any_element(),
        )
    }

    /// "Hoy" and the calendar, in the header of the vault panel.
    pub(super) fn journal_shortcuts(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let today = Button::ghost("journal-today", &theme, "Hoy")
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_daily_note(window, cx);
            }));
        let trigger = IconButton::new("journal-calendar", &theme, Icon::Calendar)
            .size(26.0)
            .icon_size(14.0)
            .tooltip("Calendario del diario")
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.toggle_calendar(CalendarFrom::Sidebar, cx);
            }));
        let calendar = self.calendar_popover(CalendarFrom::Sidebar, trigger, cx);
        vec![
            div()
                .debug_selector(|| "journal-today".into())
                .flex_none()
                .child(today)
                .into_any_element(),
            // The popover's own box is not centred by the header.
            div()
                .flex_none()
                .h(px(26.0))
                .flex()
                .items_center()
                .child(calendar)
                .into_any_element(),
        ]
    }

    /// Previous day, the date (with the calendar) and next day; only on a day of the diary.
    pub(super) fn journal_nav(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let day = self.shown_day()?;
        let previous = arrow(
            self,
            "journal-prev",
            Rotation::Deg180,
            move |app, window, cx| app.show_journal_day(day.prev(), window, cx),
            cx,
        );
        let next = arrow(
            self,
            "journal-next",
            Rotation::None,
            move |app, window, cx| app.show_journal_day(day.next(), window, cx),
            cx,
        );
        let trigger = date_button(self, day, cx);
        let calendar = self.calendar_popover(CalendarFrom::Note, trigger, cx);
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(previous)
                .child(calendar)
                .child(next)
                .into_any_element(),
        )
    }

    pub(super) fn render_blank_day(
        &mut self,
        day: Day,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let header = div()
            .flex_none()
            .h(px(40.0))
            .px(px(20.0))
            .flex()
            .items_center()
            .justify_end()
            .children(self.journal_nav(cx));
        let exists = self.journal.data.day == Some(day) && self.journal.data.note.is_some();
        let label = if exists { "Abrir nota" } else { "Crear nota" };
        let create = Button::secondary("journal-create", &theme, label).on_click(cx.listener(
            move |app, _: &ClickEvent, window, cx| app.open_journal_day(day, window, cx),
        ));
        let intro = div()
            .flex_none()
            .py(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.0))
            .child(icon(Icon::Calendar, 32.0, c.muted))
            .child(
                div()
                    .text_size(px(theme.typography.ui_size_xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(day_label(day)),
            )
            .child(div().text_color(c.muted).child("Este día no tiene nota."))
            .child(
                div()
                    .debug_selector(|| "journal-create".into())
                    .child(create),
            );
        // Without the right panel, the day is told here.
        let width = f32::from(window.viewport_size().width);
        let below = (!self.inspector_shown(width)).then(|| {
            div()
                .w_full()
                .max_w(px(420.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(self.day_sections(cx))
        });
        let body = ScrollArea::new("journal-blank", &theme)
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .px(px(20.0))
            .pb(px(20.0))
            .child(intro)
            .children(below);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }

    /// Buttons of the day panel.
    fn day_actions(&mut self, data: &DayData, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = self.theme;
        let held = |id: &'static str, button: Button| {
            div()
                .debug_selector(move || id.into())
                .flex_none()
                .child(button.size(ButtonSize::Sm))
                .into_any_element()
        };
        let mut out = Vec::new();
        if data.carry.is_some() {
            let label = "Pasar lo pendiente a hoy";
            let carry = Button::secondary("day-carry", &theme, label)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.ask_carry(cx)));
            out.push(held("day-carry", carry));
        }
        let release = Button::secondary("day-release", &theme, "Resumen de versión")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.ask_release(window, cx)));
        out.push(held("day-release", release));
        out
    }

    /// The day panel: what waits, what was done and what changed. Empty sections are left out.
    pub(super) fn day_sections(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(day) = self.shown_day() else {
            return Vec::new();
        };
        let theme = self.theme;
        let mut out = vec![caption(&theme, day_label(day).to_uppercase()).into_any_element()];
        if self.journal.data.day != Some(day) {
            out.push(caption(&theme, "Leyendo el día…").into_any_element());
            return out;
        }
        let data = self.journal.data.clone();
        let actions = self.day_actions(&data, cx);
        if !actions.is_empty() {
            out.push(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .children(actions)
                    .into_any_element(),
            );
        }
        let head = out.len();

        let waiting: Vec<DayRow> = data.overdue.iter().chain(&data.due).cloned().collect();
        let title = if data.is_today {
            "ATRASADAS Y PARA HOY"
        } else {
            "VENCÍAN ESTE DÍA"
        };
        self.row_section(&mut out, "due", title, AppIcon::Due, &waiting, cx);
        self.row_section(
            &mut out,
            "active",
            "EN CURSO",
            AppIcon::Task,
            &data.active,
            cx,
        );
        self.row_section(&mut out, "done", "HECHO", AppIcon::TaskDone, &data.done, cx);
        self.agent_section(&mut out, &data.agents, cx);
        self.changed_section(&mut out, &data, cx);
        self.commit_section(&mut out, &data, day);

        if out.len() == head {
            out.push(caption(&theme, "Nada que mostrar este día.").into_any_element());
        }
        out
    }

    fn section_title(&self, key: &'static str, title: &str, glyph: AppIcon) -> AnyElement {
        let theme = self.theme;
        div()
            .debug_selector(move || format!("day-{key}"))
            .flex_none()
            .pt(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(icons::icon(glyph, 12.0, theme.colors.muted))
            .child(caption(&theme, title.to_string()))
            .into_any_element()
    }

    fn day_row(
        &self,
        id: (&'static str, usize),
        title: &str,
        detail: &str,
        late: Option<&str>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = self.theme;
        let c = theme.colors;
        div()
            .id(id)
            .debug_selector(move || format!("day-{}-{}", id.0, id.1))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .bg(c.surface_2)
            .hover(move |s| s.bg(c.surface_3))
            .child(div().flex_1().min_w_0().truncate().child(title.to_string()))
            .when_some(late.map(str::to_string), |d, late| {
                d.child(
                    div()
                        .debug_selector(move || format!("day-late-{}-{}", id.0, id.1))
                        .flex_none()
                        .text_size(px(theme.typography.ui_size_xs))
                        .text_color(c.warning)
                        .child(late),
                )
            })
            .when(!detail.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .max_w(px(90.0))
                        .truncate()
                        .text_size(px(theme.typography.ui_size_xs))
                        .text_color(c.muted)
                        .child(detail.to_string()),
                )
            })
    }

    fn row_section(
        &self,
        out: &mut Vec<AnyElement>,
        key: &'static str,
        title: &str,
        glyph: AppIcon,
        rows: &[DayRow],
        cx: &mut Context<Self>,
    ) {
        if rows.is_empty() {
            return;
        }
        out.push(self.section_title(key, title, glyph));
        for (index, row) in rows.iter().enumerate() {
            let id = row.id.clone();
            out.push(
                self.day_row((key, index), &row.title, &row.detail, row.late.as_deref())
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_note(&id, window, cx);
                    }))
                    .into_any_element(),
            );
        }
    }

    fn agent_section(
        &self,
        out: &mut Vec<AnyElement>,
        sections: &[AgentSection],
        cx: &mut Context<Self>,
    ) {
        if sections.iter().all(|s| s.lines.is_empty()) {
            return;
        }
        let theme = self.theme;
        let c = theme.colors;
        out.push(self.section_title("agents", "AGENTES", AppIcon::Claimed));
        let mut index = 0_usize;
        for section in sections.iter().filter(|s| !s.lines.is_empty()) {
            out.push(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(theme.typography.ui_size_sm))
                    .child(section.project.clone())
                    .into_any_element(),
            );
            for line in &section.lines {
                let link = line.link.clone();
                let about = format!("{} · {} · {}", line.time, line.kind.word(), line.agent);
                out.push(
                    div()
                        .id(("day-agent", index))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(c.surface_2)
                        .child(line.text.clone())
                        .child(
                            div()
                                .truncate()
                                .text_size(px(theme.typography.ui_size_xs))
                                .text_color(c.muted)
                                .child(about),
                        )
                        .when_some(link, |d, link| {
                            d.cursor_pointer()
                                .hover(move |s| s.bg(c.surface_3))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(theme.typography.ui_size_sm))
                                        .text_color(c.accent)
                                        .child(link.clone()),
                                )
                                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                    app.follow_day_link(&link, window, cx);
                                }))
                        })
                        .into_any_element(),
                );
                index += 1;
            }
        }
    }

    fn follow_day_link(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let found = service.read().resolve_link(name);
        match found {
            Some(id) => self.open_note(&id, window, cx),
            None => self.notify_user("Esa nota ya no existe", cx),
        }
    }

    fn changed_section(&self, out: &mut Vec<AnyElement>, data: &DayData, cx: &mut Context<Self>) {
        if data.notes.is_empty() && data.boards.is_empty() {
            return;
        }
        out.push(self.section_title("changed", "ÚLTIMA MODIFICACIÓN ESTE DÍA", AppIcon::Note));
        for (index, row) in data.notes.iter().enumerate() {
            let id = row.id.clone();
            out.push(
                self.day_row(("changed", index), &row.title, &row.detail, None)
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_note(&id, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        for (index, (path, title)) in data.boards.iter().enumerate() {
            let path = path.clone();
            out.push(
                self.day_row(("changed-board", index), title, "Pizarra", None)
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_canvas(path.clone(), window, cx);
                    }))
                    .into_any_element(),
            );
        }
    }

    /// Projects without commits that day, or outside git, say nothing; the ones git failed on
    /// share one line.
    fn commit_section(&self, out: &mut Vec<AnyElement>, data: &DayData, day: Day) {
        let theme = self.theme;
        let c = theme.colors;
        let mut found = Vec::new();
        let mut failed = Vec::new();
        let mut missing = false;
        for repo in &data.repos {
            if let Some(read) = self.journal.commits.get(&(day, repo.key.clone())) {
                match &read.result {
                    Ok(commits) if !commits.is_empty() => found.push((repo, commits)),
                    Ok(_) => {}
                    Err(error) => {
                        missing |= *error == GitError::Missing;
                        failed.push(repo.name.as_str());
                    }
                }
            }
        }
        if found.is_empty() && failed.is_empty() {
            return;
        }
        out.push(self.section_title("commits", "COMMITS", AppIcon::Project));
        for (repo, commits) in found {
            out.push(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(theme.typography.ui_size_sm))
                    .child(repo.name.clone())
                    .into_any_element(),
            );
            for commit in commits {
                out.push(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(8.0))
                        .px(px(8.0))
                        .text_size(px(theme.typography.ui_size_sm))
                        .child(
                            div()
                                .flex_none()
                                .text_color(c.muted)
                                .child(commit.time.clone()),
                        )
                        .child(div().flex_1().min_w_0().child(commit.subject.clone()))
                        .into_any_element(),
                );
            }
        }
        if !failed.is_empty() {
            let text = if missing {
                "No se encontró git.".to_string()
            } else {
                format!("No se pudo leer git en: {}.", failed.join(", "))
            };
            out.push(caption(&theme, text).into_any_element());
        }
    }
}

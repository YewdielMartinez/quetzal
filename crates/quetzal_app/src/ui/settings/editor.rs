//! Font, measures, default view and autosave.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context};
use mk_ui::{Button, NumberStepper, SegmentedControl, Toggle};

use super::kit::{pref, Kit};
use crate::app::{Effect, QuetzalApp};
use crate::settings::{Helps, View, AUTOSAVE_MS, FONT_SIZE, LINE_SPACING};

const WIDTHS: [u32; 4] = [640, 760, 900, 0];
const VIEWS: [View; 3] = [View::Edit, View::Preview, View::Split];

impl QuetzalApp {
    pub(super) fn editor_section(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let prefs = self.settings.editor.clone();
        let font = self
            .settings_view
            .as_ref()
            .map(|v| div().w(px(200.0)).child(v.font.clone()));
        let stepper = |id: &'static str, value: u32, (lo, hi): (u32, u32), step: i64| {
            NumberStepper::new(id, &theme, i64::from(value))
                .range(i64::from(lo), i64::from(hi))
                .step(step)
        };
        let size = stepper("settings-font-size", prefs.font_size, FONT_SIZE, 1).on_change(pref(
            cx,
            Effect::Editors,
            |s, v: i64| s.editor.font_size = v as u32,
        ));
        let spacing = stepper("settings-line-spacing", prefs.line_spacing, LINE_SPACING, 5)
            .on_change(pref(cx, Effect::Editors, |s, v: i64| {
                s.editor.line_spacing = v as u32;
            }));
        let width = SegmentedControl::new(
            "settings-width",
            &theme,
            ["640", "760", "900", "Sin límite"],
        )
        .selected(
            WIDTHS
                .iter()
                .position(|w| *w == prefs.max_width)
                .unwrap_or(1),
        )
        .on_change(pref(cx, Effect::Save, |s, ix: usize| {
            s.editor.max_width = WIDTHS[ix.min(3)];
        }));
        let wrap = Toggle::new("settings-wrap", &theme)
            .on(prefs.wrap)
            .on_change(pref(cx, Effect::Save, |s, on| s.editor.wrap = on));
        let numbers = Toggle::new("settings-numbers", &theme)
            .on(prefs.line_numbers)
            .on_change(pref(cx, Effect::Save, |s, on| s.editor.line_numbers = on));
        let view =
            SegmentedControl::new("settings-view", &theme, ["Edición", "Previa", "Dividida"])
                .selected(
                    VIEWS
                        .iter()
                        .position(|v| *v == prefs.default_view)
                        .unwrap_or(0),
                )
                .on_change(pref(cx, Effect::View, |s, ix: usize| {
                    s.editor.default_view = VIEWS[ix.min(2)];
                }));
        let autosave = stepper("settings-autosave", prefs.autosave_ms, AUTOSAVE_MS, 100).on_change(
            pref(cx, Effect::Save, |s, v: i64| {
                s.editor.autosave_ms = v as u32;
            }),
        );

        let helps = prefs.helps;
        let help_toggle = |id: &'static str, on: bool, set: fn(&mut Helps, bool)| {
            Toggle::new(id, &theme)
                .on(on)
                .on_change(pref(cx, Effect::Save, move |s, on| {
                    set(&mut s.editor.helps, on);
                }))
        };
        let lists = help_toggle("settings-help-lists", helps.continue_lists, |h, on| {
            h.continue_lists = on;
        });
        let pairs = help_toggle("settings-help-pairs", helps.auto_close, |h, on| {
            h.auto_close = on;
        });
        let url = help_toggle("settings-help-url", helps.paste_url, |h, on| {
            h.paste_url = on;
        });
        let bar = help_toggle("settings-help-bar", helps.format_bar, |h, on| {
            h.format_bar = on;
        });
        let slash = help_toggle("settings-help-slash", helps.slash_menu, |h, on| {
            h.slash_menu = on;
        });
        let complete = help_toggle("settings-help-complete", helps.autocomplete, |h, on| {
            h.autocomplete = on;
        });
        let sheet = Button::secondary("settings-help-open", &theme, "Abrir ayuda")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| app.open_help(window, cx)));

        let finish = SegmentedControl::new("set-on-finish", &kit.theme, ["En revisión", "Hecha"])
            .compact(true)
            .selected(usize::from(self.settings.tasks.new_board_done))
            .on_change(pref(cx, Effect::Save, |s, index: usize| {
                s.tasks.new_board_done = index == 1;
            }));

        vec![
            kit.group(
                "Ayudas al escribir",
                vec![
                    kit.row(
                        "Continuar listas",
                        "Enter repite la viñeta o la casilla; en un elemento vacío la quita.",
                        lists,
                    ),
                    kit.row(
                        "Cerrar pares",
                        "Completa (, [, ** y las comillas invertidas, y envuelve la selección.",
                        pairs,
                    ),
                    kit.row(
                        "Enlace al pegar",
                        "Pegar una dirección web sobre una selección crea el enlace.",
                        url,
                    ),
                    kit.row("Barra de formato", "Aparece al seleccionar texto.", bar),
                    kit.row(
                        "Menú /",
                        "Escribe / al empezar una línea o tras un espacio.",
                        slash,
                    ),
                    kit.row(
                        "Autocompletado",
                        "Sugerencias al escribir [[, # y @.",
                        complete,
                    ),
                    kit.row(
                        "Cómo dar formato",
                        "Hoja con cada formato y su ejemplo.",
                        sheet,
                    ),
                ],
            ),
            kit.group(
                "Texto",
                vec![
                    kit.row(
                        "Fuente",
                        "Solo se listan las instaladas.",
                        div().children(font),
                    ),
                    kit.row("Tamaño", "", kit.with_value(size, "px")),
                    kit.row(
                        "Interlineado",
                        "Alto de línea respecto al tamaño.",
                        kit.with_value(spacing, "%"),
                    ),
                    kit.row(
                        "Ancho máximo de línea",
                        "Columna centrada del editor y de la vista previa, en px.",
                        width,
                    ),
                    kit.row(
                        "Ajuste de línea",
                        "Parte las líneas largas en vez de desplazar de lado.",
                        wrap,
                    ),
                    kit.row("Números de línea", "", numbers),
                ],
            ),
            kit.group(
                "Tareas",
                vec![kit.row(
                    "Al terminar un agente",
                    "Valor inicial de los tableros nuevos. Cada tablero tiene el suyo.",
                    finish,
                )],
            ),
            kit.group(
                "Notas",
                vec![
                    kit.row(
                        "Vista por defecto",
                        "También cambia la vista actual. Ctrl+E alterna edición y previa.",
                        view,
                    ),
                    kit.row(
                        "Guardado automático",
                        "Pausa al escribir tras la que se guarda.",
                        kit.with_value(autosave, "ms"),
                    ),
                ],
            ),
        ]
    }
}

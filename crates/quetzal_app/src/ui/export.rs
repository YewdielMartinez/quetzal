//! The body of the export dialog.

use gpui::{div, img, prelude::*, px, Context, Div, ImageSource};
use mk_ui::{Checkbox, SegmentedControl};

use crate::app::{Export, QuetzalApp, SetExport};
use crate::icons::{self, AppIcon};

const PREVIEW_H: f32 = 150.0;

impl QuetzalApp {
    pub(super) fn export_body(&self, state: &Export, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let c = theme.colors;
        let app = cx.weak_entity();
        let segments = |id: &'static str,
                        labels: &[&'static str],
                        chosen: usize,
                        set: fn(usize) -> SetExport| {
            let app = app.clone();
            SegmentedControl::new(id, &theme, labels.to_vec())
                .compact(true)
                .selected(chosen)
                .on_change(move |index, _, cx| {
                    // A failed update means the window is gone.
                    let _ = app.update(cx, |app, cx| app.set_export(set(index), cx));
                })
        };
        let check =
            |id: &'static str, label: &'static str, on: bool, set: fn(bool) -> SetExport| {
                let app = app.clone();
                div()
                    .debug_selector(move || id.into())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Checkbox::new(id, &theme)
                            .checked(on)
                            .on_change(move |on, _, cx| {
                                let _ = app.update(cx, |app, cx| app.set_export(set(on), cx));
                            }),
                    )
                    .child(label)
            };
        let row = |label: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(div().text_color(c.muted).child(label))
        };
        let size = match &state.sizes {
            None => "Calculando…".to_string(),
            Some(Ok(sizes)) if !state.svg => sizes
                .get(usize::from(state.scale).saturating_sub(1))
                .map(|s| format!("{} × {} píxeles", s.width, s.height))
                .unwrap_or_default(),
            _ => String::new(),
        };
        let preview = div()
            .h(px(PREVIEW_H))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(8.0))
            // The colours of the export, whatever the theme.
            .bg(state.preview_background())
            .children(state.preview.clone().map(|picture| {
                img(ImageSource::Render(picture))
                    .max_w_full()
                    .max_h(px(PREVIEW_H))
                    .object_fit(gpui::ObjectFit::Contain)
            }));
        let kind = if state.svg {
            AppIcon::ExportSvg
        } else {
            AppIcon::ExportImage
        };
        let format = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(icons::icon(kind, 16.0, c.muted))
            .child(segments(
                "export-format",
                &["PNG", "SVG"],
                usize::from(state.svg),
                |i| SetExport::Svg(i == 1),
            ));
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(preview)
            .child(row("Formato").child(format))
            .when(!state.svg, |d| {
                d.child(row("Escala").child(segments(
                    "export-scale",
                    &["1x", "2x", "3x"],
                    usize::from(state.scale).saturating_sub(1),
                    |i| SetExport::Scale(i as u8 + 1),
                )))
            })
            .child(row("Colores").child(segments(
                "export-colors",
                &["Claros", "Oscuros"],
                usize::from(state.dark),
                |i| SetExport::Dark(i == 1),
            )))
            .when(!state.selection.is_empty(), |d| {
                d.child(row("Contenido").child(segments(
                    "export-scope",
                    &["Toda la pizarra", "La selección"],
                    usize::from(state.only_selection),
                    |i| SetExport::Selection(i == 1),
                )))
            })
            .child(check(
                "export-background",
                "Con fondo",
                state.background,
                SetExport::Background,
            ))
            .child(check(
                "export-embed",
                "Incluir la pizarra para volver a editarla",
                state.embed,
                SetExport::Embed,
            ))
            .child(
                div()
                    .text_size(px(theme.typography.ui_size_sm))
                    .text_color(c.muted)
                    .child(format!("{}   {size}", state.file_name())),
            )
            .children(
                state
                    .problem()
                    .map(|p| div().text_color(c.warning).child(p)),
            )
    }
}

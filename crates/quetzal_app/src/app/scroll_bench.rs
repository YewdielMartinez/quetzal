//! Development (`--scroll-bench`, with `--open-note`): scrolls the preview by itself and prints
//! what each frame costs, once the boards of the note are read.

use std::time::{Duration, Instant};

use gpui::{point, px, Context, Window};

use super::QuetzalApp;
use crate::canvas::embed;

const FRAMES: usize = 180;

#[derive(Default)]
pub struct ScrollBench {
    frame: usize,
    last: Option<Instant>,
    interval: Vec<f64>,
    painting: Vec<f64>,
}

impl QuetzalApp {
    pub(crate) fn scroll_bench_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ready = !self.embeds.shown.is_empty();
        let max = f32::from(self.preview_scroll.max_offset().height);
        let Some(bench) = &mut self.scroll_bench else {
            return;
        };
        window.request_animation_frame();
        let painted = embed::take_painting();
        if !ready || max <= 0.0 {
            return;
        }
        let now = Instant::now();
        // The first frames carry the reading of the boards.
        if bench.frame > 10 {
            if let Some(last) = bench.last {
                bench.interval.push((now - last).as_secs_f64() * 1000.0);
                bench.painting.push(millis(painted));
            }
        }
        bench.last = Some(now);
        bench.frame += 1;
        // Down and back.
        let half = FRAMES / 2;
        let step = bench.frame % FRAMES;
        let t = step.min(FRAMES - step) as f32 / half as f32;
        self.preview_scroll.set_offset(point(px(0.0), px(-max * t)));
        if bench.frame < FRAMES * 3 {
            return;
        }
        println!(
            "desplazar la nota ({} pizarras, {max:.0} px)\n  entre cuadros: {}\n  pintar pizarras: {}",
            self.embeds.shown.len(),
            summary(&mut bench.interval),
            summary(&mut bench.painting)
        );
        self.scroll_bench = None;
        cx.quit();
    }
}

fn millis(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn summary(values: &mut [f64]) -> String {
    if values.is_empty() {
        return "-".into();
    }
    values.sort_by(f64::total_cmp);
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let at = |q: f64| values[((values.len() - 1) as f64 * q) as usize];
    format!(
        "media {mean:.1} ms, p50 {:.1}, p95 {:.1}, máx {:.1}",
        at(0.5),
        at(0.95),
        at(1.0)
    )
}

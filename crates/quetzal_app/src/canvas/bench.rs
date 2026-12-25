//! Development (`--canvas-bench`): moves the view and drags by itself, and prints what each frame
//! costs.

use std::time::{Duration, Instant};

use gpui::{Context, Window};

use eco_canvas::Point;

use super::camera::Camera;
use super::interact::{Gesture, Mods, Press};
use super::tool::Tool;
use super::CanvasView;

const FRAMES: usize = 90;
/// From this phase on the view is still and the pointer drags.
const DRAGS: usize = 4;
const PHASES: [&str; 8] = [
    "todo a la vista, mover",
    "todo a la vista, zoom",
    "al 100 %, mover",
    "al 100 %, zoom",
    "arrastrar un elemento",
    "arrastrar todos los elementos",
    "marco de selección",
    "lápiz",
];

#[derive(Default)]
pub struct Bench {
    frame: usize,
    base: Option<Camera>,
    last: Option<Instant>,
    cpu: Vec<f64>,
    interval: Vec<f64>,
    elements: usize,
    /// When the open started, until the pictures are on screen.
    opened: Option<Instant>,
    said_first: bool,
}

fn ms(d: Duration) -> f64 {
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

impl CanvasView {
    /// Places the camera for the frame about to be painted.
    pub(super) fn bench_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Drags are measured with the guides on, the dearer path.
        if self.bench.is_some() {
            (self.prefs.guides, self.prefs.grid) = (true, false);
        }
        let (size, bounds) = (self.size, self.editor().and_then(|e| e.scene().bounds()));
        let Some(bench) = &mut self.bench else {
            return;
        };
        if self.board.is_none() {
            return;
        }
        let (phase, step) = (bench.frame / FRAMES, bench.frame % FRAMES);
        if step == 0 {
            let mut base = Camera::fit(bounds, size);
            if phase == 2 || phase == 3 {
                base.set_zoom_at([size[0] / 2.0, size[1] / 2.0], 1.0);
            }
            bench.base = Some(base);
        }
        let Some(base) = bench.base else {
            return;
        };
        let mut camera = base;
        if phase >= DRAGS {
            self.camera = camera;
            self.bench_drag(phase - DRAGS, step, window, cx);
            return;
        }
        // Out and back.
        let t = (step.min(FRAMES - step) as f32) / (FRAMES / 2) as f32;
        if phase % 2 == 0 {
            camera.pan(-300.0 * t, -200.0 * t);
        } else {
            camera.zoom_at([size[0] / 2.0, size[1] / 2.0], 4.0_f64.powf(f64::from(t)));
        }
        self.camera = camera;
    }

    /// One move of the pointer of a drag; the drag starts over at the first frame of its phase
    /// and is given up at its end, so the file is left as it was.
    fn bench_drag(
        &mut self,
        which: usize,
        step: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start: Point = self
            .camera
            .to_world([self.size[0] / 2.0, self.size[1] / 2.0]);
        let t = step as f64 / self.camera.zoom;
        let at = [start[0] + t * 2.0, start[1] + t];
        self.act(window, cx, |ui, editor, env| {
            if step == 0 {
                ui.cancel(editor);
                ui.choose(
                    if which == 3 {
                        Tool::Pencil
                    } else {
                        Tool::Select
                    },
                    false,
                );
                let scene = editor.scene();
                let gesture = match which {
                    0 | 1 => {
                        let mut ids: Vec<_> =
                            scene.elements().iter().map(|e| e.id.clone()).collect();
                        if which == 0 {
                            ids = ids.split_off(ids.len() / 2);
                            ids.truncate(1);
                        }
                        Some(Gesture::Move {
                            ids,
                            copies: None,
                            clicked: None,
                        })
                    }
                    2 => Some(Gesture::Marquee {
                        base: Vec::new(),
                        area: Default::default(),
                    }),
                    _ => None,
                };
                match gesture {
                    Some(gesture) => {
                        ui.select(Vec::new());
                        editor.begin();
                        ui.press = Some(Press {
                            start,
                            moved: true,
                            gesture,
                            before: Vec::new(),
                        });
                    }
                    None => ui.down(editor, env, start, Mods::default(), 1),
                }
            } else {
                ui.drag(editor, env, at, Mods::default());
            }
            if step == FRAMES - 1 {
                ui.cancel(editor);
                ui.select(Vec::new());
            }
        });
    }

    /// Records a painted frame and asks for the next one.
    pub(super) fn painted(
        &mut self,
        cpu: Duration,
        elements: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.board.is_none() {
            return;
        }
        // With pictures, measuring starts once they are all on screen.
        let waiting = !self.pictures.all_ready();
        if let Some(bench) = self.bench.as_mut().filter(|b| b.frame == 0) {
            if let Some(start) = self.opening {
                bench.opened.get_or_insert(start);
                if !bench.said_first {
                    bench.said_first = true;
                    println!(
                        "abrir: {:.0} ms hasta el primer cuadro ({elements} elementos a la vista)",
                        ms(start.elapsed())
                    );
                }
            }
            if waiting {
                self.opening = None;
                window.request_animation_frame();
                return;
            }
            if let Some(start) = bench.opened.take() {
                println!("imágenes listas: {:.0} ms", ms(start.elapsed()));
            }
            self.opening = None;
        }
        let Some(bench) = &mut self.bench else {
            return;
        };
        let now = Instant::now();
        // The first frame of a phase carries the jump to it.
        if bench.frame % FRAMES != 0 {
            bench.cpu.push(ms(cpu));
            if let Some(last) = bench.last {
                bench.interval.push(ms(now - last));
            }
            bench.elements = bench.elements.max(elements);
        }
        bench.last = Some(now);
        bench.frame += 1;
        if bench.frame % FRAMES == 0 {
            let phase = bench.frame / FRAMES - 1;
            println!(
                "{} (hasta {} elementos)\n  cpu: {}\n  entre cuadros: {}",
                PHASES[phase],
                bench.elements,
                summary(&mut bench.cpu),
                summary(&mut bench.interval)
            );
            bench.cpu.clear();
            bench.interval.clear();
            bench.elements = 0;
            if phase + 1 == PHASES.len() {
                self.bench = None;
                cx.quit();
                return;
            }
        }
        window.request_animation_frame();
    }
}

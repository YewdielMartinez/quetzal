//! What was already computed for each element. An element is rebuilt only when it changes: the
//! editor replaces its `Arc`, so the pointer is the key to notice it.

use std::collections::HashMap;
use std::sync::Arc;

use eco_canvas::{Element, ElementId, Scene};

use super::mesh::{self, Mesh};
use super::sketch::Part;

struct Entry {
    /// Kept so its address cannot be reused while it is the key.
    element: Arc<Element>,
    parts: Option<Vec<Part>>,
    bucket: i8,
    mesh: Arc<Mesh>,
}

#[derive(Default)]
pub struct Cache {
    entries: HashMap<ElementId, Entry>,
    /// Counters for the tests.
    pub sketched: usize,
    pub meshed: usize,
}

fn zoom_of(bucket: i8) -> f64 {
    f64::from(bucket).exp2()
}

/// Whether the two differ at most in where they are: their drawing is the same, moved.
fn only_moved(a: &Element, b: &Element) -> bool {
    a.seed == b.seed
        && a.angle == b.angle
        && a.rect.w == b.rect.w
        && a.rect.h == b.rect.h
        && a.style == b.style
        && a.kind == b.kind
}

fn entry(element: &Arc<Element>, mut parts: Option<Vec<Part>>, bucket: i8) -> Entry {
    let mesh = Arc::new(mesh::build(element, &mut parts, zoom_of(bucket)));
    Entry {
        element: element.clone(),
        parts,
        bucket,
        mesh,
    }
}

impl Cache {
    fn current(&self, element: &Arc<Element>) -> Option<&Entry> {
        self.entries
            .get(&element.id)
            .filter(|e| Arc::ptr_eq(&e.element, element))
    }

    /// The mesh of another zoom level, good enough to show while the right one waits its turn.
    pub fn stale(&self, element: &Arc<Element>, bucket: i8) -> Option<Arc<Mesh>> {
        self.current(element)
            .filter(|e| e.bucket != bucket)
            .map(|e| e.mesh.clone())
    }

    pub fn get(&mut self, element: &Arc<Element>, bucket: i8) -> Arc<Mesh> {
        // Dragging many elements must not draw them all again on every move.
        if let Some(entry) = self.entries.get_mut(&element.id) {
            if !Arc::ptr_eq(&entry.element, element) && only_moved(&entry.element, element) {
                entry.element = element.clone();
            }
        }
        if let Some(found) = self.current(element).filter(|e| e.bucket == bucket) {
            return found.mesh.clone();
        }
        let parts = self
            .entries
            .remove(&element.id)
            .filter(|e| Arc::ptr_eq(&e.element, element))
            .and_then(|e| e.parts);
        let sketched = parts.is_none();
        let new = entry(element, parts, bucket);
        self.sketched += usize::from(sketched && new.parts.is_some());
        self.meshed += 1;
        let mesh = new.mesh.clone();
        self.entries.insert(element.id.clone(), new);
        mesh
    }

    /// Builds many at once on every core: for opening a board, off the UI thread.
    pub fn prebuild(&mut self, elements: &[&Arc<Element>], bucket: i8) {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let chunk = elements.len().div_ceil(cores).max(64);
        std::thread::scope(|scope| {
            let workers: Vec<_> = elements
                .chunks(chunk)
                .map(|some| {
                    scope.spawn(move || {
                        some.iter()
                            .map(|e| (e.id.clone(), entry(e, None, bucket)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            for worker in workers {
                // A worker that failed leaves its elements to be built when they are painted.
                if let Ok(built) = worker.join() {
                    self.entries.extend(built);
                }
            }
        });
    }

    /// Forgets deleted elements once they are many.
    pub fn prune(&mut self, scene: &Scene) {
        if self.entries.len() > scene.elements().len() + 256 {
            self.entries.retain(|id, _| scene.get(id).is_some());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Command, Editor, Kind, Rect};

    fn board() -> Editor {
        let mut editor = Editor::new(Scene::new(), 1);
        let shapes = ["a", "b"].map(|id| {
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            };
            Element::new(id.into(), Kind::Rectangle, rect)
        });
        editor.apply(Command::Add(shapes.into())).unwrap();
        editor
    }

    fn paint(cache: &mut Cache, editor: &Editor, bucket: i8) {
        for element in editor.scene().elements() {
            cache.get(element, bucket);
        }
    }

    #[test]
    fn only_the_changed_element_is_rebuilt_and_zoom_keeps_sketches() {
        let mut editor = board();
        let mut cache = Cache::default();
        paint(&mut cache, &editor, 0);
        paint(&mut cache, &editor, 0);
        assert_eq!((cache.sketched, cache.meshed), (2, 2));
        let first = editor.scene().elements()[0].clone();
        assert!(cache.stale(&first, 2).is_some());
        paint(&mut cache, &editor, 2);
        assert_eq!((cache.sketched, cache.meshed), (2, 4));
        // Moving keeps the drawing; another size does not.
        editor
            .apply(Command::Translate {
                ids: vec!["b".into()],
                by: [5.0, 0.0],
            })
            .unwrap();
        paint(&mut cache, &editor, 2);
        assert_eq!((cache.sketched, cache.meshed), (2, 4));
        let from = editor.scene().elements()[1].local_bounds();
        editor
            .apply(Command::Resize {
                ids: vec!["b".into()],
                from,
                to: Rect { w: 150.0, ..from },
            })
            .unwrap();
        paint(&mut cache, &editor, 2);
        assert_eq!((cache.sketched, cache.meshed), (3, 5));
    }

    #[test]
    fn prebuilt_entries_are_reused() {
        let editor = board();
        let mut cache = Cache::default();
        let all: Vec<_> = editor.scene().elements().iter().collect();
        cache.prebuild(&all, 0);
        paint(&mut cache, &editor, 0);
        assert_eq!(cache.meshed, 0);
    }
}

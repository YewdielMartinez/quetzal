//! "Pasar lo pendiente a hoy": the unchecked boxes of the last day with a note, copied to
//! today's. Today is written first, so a failure half way repeats a line and never loses one.

use std::path::PathBuf;

use eco_journal::{carry, pending, Day, Pending};
use gpui::{Context, Window};
use mk_ui::toast::Toast;
use quetzal_vault::{NoteId, Vault};

use super::{create, system_day, Diary};
use crate::app::{Dialog, QuetzalApp};

/// The dialog: every line starts chosen.
pub struct CarryOver {
    pub day: Day,
    from: NoteId,
    pub lines: Vec<Pending>,
    pub chosen: Vec<bool>,
}

impl CarryOver {
    pub fn count(&self) -> usize {
        self.chosen.iter().filter(|c| **c).count()
    }
}

/// The nearest earlier day that has a note, while that note still has unchecked boxes.
pub fn waiting(vault: &Vault, today: Day, diary: &Diary) -> Option<(Day, NoteId)> {
    let day = diary.days(vault).range(..today).next_back().copied()?;
    let id = diary.note_of(vault, day)?;
    let left = !pending(vault.get(&id)?.body()).is_empty();
    left.then_some((day, id))
}

/// What a `[[link]]` to `id` says: its name, or its path when another note has the name.
fn link_name(vault: &Vault, id: &NoteId) -> Option<String> {
    let rel = &vault.get(id)?.rel_path;
    let path = rel.strip_suffix(".md").unwrap_or(rel);
    let name = path.rsplit('/').next().unwrap_or(path);
    let same = vault.resolve_link(name).as_ref() == Some(id);
    Some(if same { name } else { path }.to_string())
}

enum Failed {
    /// Nothing changed.
    Today(String),
    /// Today has the lines; the old note does not say so.
    Before(String),
    Gone,
}

/// Runs on the writer thread, with the index already up to date with the disk.
fn move_lines(
    vault: &mut Vault,
    dir: &std::path::Path,
    diary: &Diary,
    today: Day,
    from: &NoteId,
    chosen: &[Pending],
) -> Result<NoteId, Failed> {
    let before = vault.get(from).ok_or(Failed::Gone)?.body().to_string();
    let to = create(vault, dir, diary, today).map_err(Failed::Today)?;
    let now = vault
        .get(&to)
        .ok_or_else(|| Failed::Today("la nota de hoy desapareció".into()))?
        .body()
        .to_string();
    let name = link_name(vault, &to).ok_or(Failed::Gone)?;
    let moved = carry(&before, &now, chosen, &name);
    if moved.before == before {
        return Err(Failed::Gone);
    }
    vault
        .save(&to, &moved.today)
        .map_err(|e| Failed::Today(e.to_string()))?;
    vault
        .save(from, &moved.before)
        .map_err(|e| Failed::Before(e.to_string()))?;
    Ok(to)
}

impl QuetzalApp {
    /// Opens the dialog with what the last note with a day left unchecked.
    pub fn ask_carry(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some((day, from)) = self.journal.data.carry.clone() else {
            return;
        };
        // What an open tab shows is newer than the index.
        let open = self.tabs.items().iter().find(|t| t.id == from);
        let body = match open {
            Some(tab) => Some(tab.editor.read(cx).text().to_string()),
            None => service.read().get(&from).map(|n| n.body().to_string()),
        };
        let lines = body.map(|b| pending(&b)).unwrap_or_default();
        if lines.is_empty() {
            return self.notify_user("No queda nada pendiente en esa nota", cx);
        }
        self.dialog = Some(Dialog::Carry(Box::new(CarryOver {
            day,
            from,
            chosen: vec![true; lines.len()],
            lines,
        })));
        cx.notify();
    }

    pub fn choose_carry(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        if let Some(Dialog::Carry(state)) = &mut self.dialog {
            if let Some(chosen) = state.chosen.get_mut(index) {
                *chosen = on;
                cx.notify();
            }
        }
    }

    /// Accepting the dialog. It runs to the end before anything else can be typed, so no
    /// autosave of old text can land between the two writes.
    pub(crate) fn carry_over(
        &mut self,
        state: CarryOver,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen: Vec<Pending> = state
            .lines
            .iter()
            .zip(&state.chosen)
            .filter(|(_, on)| **on)
            .map(|(line, _)| line.clone())
            .collect();
        if chosen.is_empty() {
            self.dialog = Some(Dialog::Carry(Box::new(state)));
            return;
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let (today, diary, from) = (system_day(), self.diary(), state.from);
        let was_blank = self.journal.blank == Some(today);
        let mut paths: Vec<PathBuf> = self.day_files(today, &diary);
        paths.extend(service.read().get(&from).map(|n| n.path().to_path_buf()));
        self.refresh_from_disk(paths, cx);

        let to = diary.note_of(&service.read(), today);
        let ids: Vec<NoteId> = [Some(from.clone()), to].into_iter().flatten().collect();
        let held = self
            .tabs
            .items()
            .iter()
            .find(|t| ids.contains(&t.id) && (t.missing || t.read_only || t.doc.in_conflict()));
        if let Some(tab) = held {
            let title = tab.title.clone();
            return self.notify_user(
                format!("Resuelve los cambios de «{title}» antes de pasar lo pendiente"),
                cx,
            );
        }
        for id in &ids {
            if let Err(e) = self.flush_tab(id, cx) {
                return self.notify_user(format!("{e}. No se pasó nada"), cx);
            }
        }
        let dir = self.vault_dir.clone();
        let done = service.submit({
            let from = from.clone();
            move |vault| move_lines(vault, &dir, &diary, today, &from, &chosen)
        });
        let result = futures::executor::block_on(done)
            .unwrap_or_else(|_| Err(Failed::Today("el hilo de escritura terminó".into())));
        let to = self.diary().note_of(&service.read(), today);
        for id in [Some(from), to.clone()].into_iter().flatten() {
            self.adopt_disk(&id, cx);
        }
        self.after_write(cx);
        match result {
            Ok(to) => {
                if was_blank {
                    self.open_note_tab(&to, window, cx);
                }
                self.toast(Toast::success("Pendientes pasados a hoy"), cx);
            }
            Err(Failed::Today(e)) => self.notify_user(
                format!("No se pudo escribir la nota de hoy: {e}. No se pasó nada"),
                cx,
            ),
            Err(Failed::Before(e)) => self.notify_user(
                format!(
                    "Se copió a hoy, pero no se pudo marcar la nota anterior: {e}. \
                     Sus casillas siguen ahí"
                ),
                cx,
            ),
            Err(Failed::Gone) => self.notify_user("Esas líneas ya no están", cx),
        }
    }
}

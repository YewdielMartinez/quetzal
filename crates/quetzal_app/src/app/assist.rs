//! Help for writing Markdown in the editor: live styling and the `[[`, `#`, `@` autocomplete.
//! Everything here runs on an edit, a caret move or a key; nothing runs while idle.

use std::collections::{BTreeMap, HashMap};

use eco_link::LinkUri;
use gpui::{Context, Entity, EntityId, Focusable as _, Hsla, Keystroke, Window};
use mk_theme::Theme;
use mk_ui::{TextField, TextHighlight};
use quetzal_vault::{LinkTarget, NoteId, RootKind, Vault};

use super::typing::{slash_hits, slash_items};
use super::QuetzalApp;
use crate::complete::{self, Candidate, Kind, Trigger};
use crate::live::{self, Style, Tint, Tone};

/// The open autocomplete.
pub struct Completion {
    pub editor: Entity<TextField>,
    pub trigger: Trigger,
    pub items: Vec<Candidate>,
    /// Shown rows: index into `items` and the matched bytes of its label.
    pub hits: Vec<(usize, Vec<usize>)>,
    pub selected: usize,
    caret: usize,
    /// The popup was placed again after the text it hangs from was painted.
    pub settled: bool,
}

fn highlight_of(style: Style, theme: &Theme) -> TextHighlight {
    let c = theme.colors;
    let color = match style.tone {
        Tone::Text => c.text,
        Tone::Heading | Tone::Link | Tone::Tag => c.accent,
        Tone::Dim => c.outline,
    };
    let background = match style.tint {
        Tint::None => None,
        Tint::Code => Some(Hsla::from(c.surface_3)),
        Tint::Tag => Some(Hsla {
            a: 0.16,
            ..Hsla::from(c.accent)
        }),
    };
    TextHighlight {
        color: color.into(),
        background,
        bold: style.bold,
        italic: style.italic,
        strikethrough: style.strike,
    }
}

/// `[label](uri)` with a label that cannot end the link early.
fn markdown_link(label: &str, uri: &str) -> String {
    format!("[{}]({uri})", label.replace(['[', ']'], ""))
}

/// The boards to link from `current`: `[[Name]]`, or with its extension when a note has the
/// name; the folder only when that is not enough.
fn boards(vault: &Vault, current: &NoteId) -> Vec<Candidate> {
    let Some(root) = vault.get(current).map(|n| n.root) else {
        return Vec::new();
    };
    vault
        .boards()
        .filter_map(|board| {
            let path = board.rel_path.rsplit_once('.').map_or("", |(path, _)| path);
            let wanted = LinkTarget::File(board.path().to_path_buf());
            let insert = [board.title(), path]
                .into_iter()
                .flat_map(|name| [name.to_string(), format!("{name}.excalidraw")])
                .find(|name| vault.board_links_target(&format!("[[{name}]]"), root) == wanted)?;
            let folder = board.rel_path.rsplit_once('/').map(|(folder, _)| folder);
            Some(Candidate {
                label: board.title().to_string(),
                detail: board
                    .project
                    .as_deref()
                    .or(folder)
                    .unwrap_or_default()
                    .to_string(),
                keys: path.to_string(),
                insert,
                board: true,
            })
        })
        .collect()
}

/// Notes to link from `current`: by title, then file name.
fn notes(vault: &Vault, current: &NoteId) -> Vec<Candidate> {
    let mut stems: HashMap<String, usize> = HashMap::new();
    for note in vault.notes() {
        *stems.entry(note.stem().to_lowercase()).or_default() += 1;
    }
    vault
        .notes()
        .filter(|n| &n.id != current)
        .map(|note| {
            let path = note
                .rel_path
                .rsplit_once('.')
                .map_or(note.rel_path.as_str(), |(path, _)| path);
            // A repeated file name needs its folder to be told apart.
            let unique = stems.get(&note.stem().to_lowercase()) == Some(&1);
            let folder = note.rel_path.rsplit_once('/').map(|(folder, _)| folder);
            Candidate {
                label: note.title().to_string(),
                detail: note
                    .project
                    .as_deref()
                    .or(folder)
                    .unwrap_or_default()
                    .to_string(),
                keys: path.to_string(),
                insert: if unique { note.stem() } else { path }.to_string(),
                board: false,
            }
        })
        .collect()
}

fn tags(vault: &Vault) -> Vec<Candidate> {
    vault
        .tags()
        .into_iter()
        .map(|(tag, count)| Candidate {
            label: tag.clone(),
            detail: if count == 1 {
                "1 nota".into()
            } else {
                format!("{count} notas")
            },
            keys: String::new(),
            insert: tag,
            board: false,
        })
        .collect()
}

/// The table a `dronte://` link names, with where it is. Dronte writes `target:` without the
/// `table/` part that its links carry.
fn table_of(uri: &str) -> Option<(String, String)> {
    if let Ok(LinkUri::DronteTable {
        connection,
        db,
        table,
    }) = uri.parse()
    {
        return Some((table, format!("{connection}/{db}")));
    }
    let rest = uri.strip_prefix("dronte://")?;
    let parts: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
    match parts.as_slice() {
        [connection, db, table] if *connection != "table" && !table.is_empty() => {
            Some(((*table).to_string(), format!("{connection}/{db}")))
        }
        _ => None,
    }
}

/// Selachi projects that are mounted, then the Dronte tables the notes mention.
fn mentions(vault: &Vault) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = vault
        .roots()
        .iter()
        .filter_map(|root| {
            let RootKind::SelachiProject { name } = &root.kind else {
                return None;
            };
            // The root is `<project>/.selachi/notes`.
            let project = root.path.parent()?.parent()?;
            let uri = LinkUri::SelachiProject {
                path: project.to_string_lossy().replace('\\', "/"),
            };
            Some(Candidate {
                label: name.clone(),
                detail: "proyecto".into(),
                keys: String::new(),
                insert: markdown_link(name, &uri.to_string()),
                board: false,
            })
        })
        .collect();
    let mut tables = BTreeMap::new();
    for note in vault.notes() {
        let target = note.front("target").into_iter();
        for uri in note.references.iter().map(String::as_str).chain(target) {
            if let Some((table, place)) = table_of(uri) {
                tables
                    .entry((table, place))
                    .or_insert_with(|| uri.to_string());
            }
        }
    }
    out.extend(tables.into_iter().map(|((table, place), uri)| Candidate {
        insert: markdown_link(&table, &uri),
        label: table,
        detail: format!("tabla · {place}"),
        keys: String::new(),
        board: false,
    }));
    out
}

/// After `!` only boards: they are what an embed draws.
fn candidates(vault: &Vault, kind: Kind, current: &NoteId, embed: bool) -> Vec<Candidate> {
    match kind {
        Kind::Note if embed => boards(vault, current),
        Kind::Note => {
            let mut all = notes(vault, current);
            all.extend(boards(vault, current));
            all
        }
        Kind::Tag => tags(vault),
        Kind::At => mentions(vault),
        // Filled without the vault.
        Kind::Slash | Kind::Template => Vec::new(),
    }
}

impl QuetzalApp {
    /// Styles an editor from its text. Edits drop the styles, so this follows each one.
    pub(crate) fn highlight(&self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let highlights = live::spans(editor.read(cx).text())
            .into_iter()
            .map(|(range, style)| (range, highlight_of(style, &self.theme)))
            .collect();
        editor.update(cx, |field, cx| field.set_highlights(highlights, cx));
    }

    pub(super) fn highlight_all(&self, cx: &mut Context<Self>) {
        for tab in self.tabs.items() {
            self.highlight(&tab.editor, cx);
        }
    }

    /// The note whose text `editor` holds.
    fn note_of_editor(&self, editor: &Entity<TextField>) -> Option<NoteId> {
        if let Some(tab) = self.tabs.items().iter().find(|t| &t.editor == editor) {
            return Some(tab.id.clone());
        }
        let detail = self.tasks.detail.as_ref()?;
        (&detail.editor == editor).then(|| detail.note.clone())?
    }

    pub(crate) fn close_completion(&mut self, cx: &mut Context<Self>) {
        if self.completion.take().is_some() {
            cx.notify();
        }
    }

    /// Matches the popup to the token under the caret. `open`: the text changed, so a popup may
    /// appear; a caret move only updates or closes the one there.
    pub(crate) fn refresh_completion(
        &mut self,
        editor: &Entity<TextField>,
        open: bool,
        cx: &mut Context<Self>,
    ) {
        let field = editor.read(cx);
        let trigger = field
            .selection()
            .is_empty()
            .then(|| complete::detect(field.text(), field.caret()))
            .flatten()
            .filter(|t| {
                let helps = self.settings.editor.helps;
                match t.kind {
                    Kind::Slash | Kind::Template => helps.slash_menu,
                    Kind::Note | Kind::Tag | Kind::At => helps.autocomplete,
                }
            });
        let caret = field.caret();
        let Some(trigger) = trigger else {
            self.dismissed = None;
            return self.close_completion(cx);
        };
        let token = (editor.entity_id(), trigger.start);
        if self.dismissed == Some(token) {
            return self.close_completion(cx);
        }
        self.dismissed = None;
        let same = self.completion.take().filter(|c| {
            &c.editor == editor
                && c.trigger.start == trigger.start
                && c.trigger.kind == trigger.kind
        });
        let (items, selected) = match same {
            Some(c) => {
                let kept = c.trigger.query == trigger.query;
                (c.items, if kept { c.selected } else { 0 })
            }
            None => {
                let current = self.note_of_editor(editor);
                let (true, Some(service), Some(note)) = (open, &self.service, current) else {
                    cx.notify();
                    return;
                };
                let items = match trigger.kind {
                    Kind::Slash => slash_items(),
                    Kind::Template => self.template_items(),
                    kind => {
                        let text = editor.read(cx).text();
                        let embed = text
                            .get(..trigger.start)
                            .is_some_and(|before| before.ends_with('!'));
                        candidates(&service.read(), kind, &note, embed)
                    }
                };
                (items, 0)
            }
        };
        let hits = match trigger.kind {
            // The `/` menu keeps its order and shows every match.
            Kind::Slash => slash_hits(&items, &trigger.query),
            _ => complete::rank(&items, &trigger.query),
        };
        self.completion = (!hits.is_empty()).then(|| Completion {
            editor: editor.clone(),
            selected: selected.min(hits.len().saturating_sub(1)),
            trigger,
            items,
            hits,
            caret,
            settled: false,
        });
        cx.notify();
    }

    /// The editor changed without editing: follow the caret.
    pub(crate) fn caret_moved(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let Some(open) = self.completion.as_ref().filter(|c| &c.editor == editor) else {
            return;
        };
        let field = editor.read(cx);
        if field.caret() != open.caret || !field.selection().is_empty() {
            self.refresh_completion(editor, false, cx);
        }
    }

    /// Keys of the open popup; `true` keeps the key from the editor.
    pub(crate) fn completion_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self.completion.as_mut() else {
            return false;
        };
        // A popup left behind by another tab or view takes no keys.
        if key.modifiers.modified() || !open.editor.focus_handle(cx).is_focused(window) {
            return false;
        }
        let rows = open.hits.len();
        match key.key.as_str() {
            "up" => open.selected = (open.selected + rows - 1) % rows,
            "down" => open.selected = (open.selected + 1) % rows,
            "enter" | "tab" => {
                let row = open.selected;
                self.accept_completion(row, cx);
            }
            "escape" => {
                self.dismissed = Some((open.editor.entity_id(), open.trigger.start));
                self.completion = None;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub fn accept_completion(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(open) = self.completion.take() else {
            return;
        };
        let Some(item) = open.hits.get(row).and_then(|(i, _)| open.items.get(*i)) else {
            return;
        };
        if matches!(open.trigger.kind, Kind::Slash | Kind::Template) {
            let (editor, trigger, insert) = (open.editor.clone(), &open.trigger, &item.insert);
            match trigger.kind {
                Kind::Slash => self.run_slash(&editor, trigger, insert, cx),
                _ => self.insert_template(&editor, trigger, insert, cx),
            }
            cx.notify();
            return;
        }
        let field = open.editor.read(cx);
        let (range, with) =
            complete::accept(field.text(), &open.trigger, field.caret(), &item.insert);
        // The accepted tag is still a token under the caret.
        self.dismissed = Some((open.editor.entity_id(), open.trigger.start));
        open.editor
            .update(cx, |field, cx| field.replace_range(range, &with, cx));
        cx.notify();
    }

    /// Development (`--open-completion`): puts the caret after the last `[[` line of the active
    /// note and opens the popup, without touching the text.
    pub(super) fn seed_completion(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.tabs.active().map(|t| t.editor.clone()) else {
            return;
        };
        let text = editor.read(cx).text();
        let Some(open) = text.rfind("[[") else {
            return;
        };
        let end = text[open..].find('\n').map_or(text.len(), |at| open + at);
        editor.update(cx, |field, cx| field.set_caret(end, cx));
        self.refresh_completion(&editor, true, cx);
        let window = self.window;
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| app.focus_editor(window, cx));
        });
    }
}

/// Which token was closed with Esc (or accepted): editor and byte where it starts.
pub type Dismissed = Option<(EntityId, usize)>;

#[cfg(test)]
#[path = "assist_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "assist_window_tests.rs"]
mod window_tests;

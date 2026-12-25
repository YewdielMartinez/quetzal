//! What an open note knows about the file behind it. The editor works with `\n`; the file keeps
//! its own line endings.

/// `\r\n` and `\r` to `\n`, as the text field does.
pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// What a change on disk means for an open note.
#[derive(Debug, PartialEq, Eq)]
pub enum External {
    Unchanged,
    /// Nothing unsaved: show this text.
    Reload(String),
    /// Both sides changed: the user decides.
    Conflict,
}

#[derive(Debug, Clone, Default)]
pub struct Document {
    /// The body as last read from or sent to disk.
    base: String,
    pub dirty: bool,
    /// The disk body while the user has not chosen between it and the editor.
    conflict: Option<String>,
}

impl Document {
    pub fn new(body: &str) -> Self {
        Self {
            base: body.to_string(),
            ..Self::default()
        }
    }

    pub fn in_conflict(&self) -> bool {
        self.conflict.is_some()
    }

    pub fn editor_text(&self) -> String {
        normalize(&self.base)
    }

    pub fn edited(&mut self, text: &str) {
        self.dirty = normalize(&self.base) != text;
    }

    /// Starts a save: returns `(previous base, text to write)`, or `None` when there is nothing
    /// to write.
    pub fn begin_save(&mut self, text: &str) -> Option<(String, String)> {
        if !self.dirty || self.conflict.is_some() {
            return None;
        }
        let next = if self.base.contains("\r\n") {
            text.replace('\n', "\r\n")
        } else {
            text.to_string()
        };
        let previous = std::mem::replace(&mut self.base, next.clone());
        self.dirty = false;
        Some((previous, next))
    }

    /// The write did not happen.
    pub fn save_failed(&mut self, previous: String) {
        self.base = previous;
        self.dirty = true;
    }

    /// Writes what is unsaved and waits for the outcome, for when the editor is about to go.
    /// `unconfirmed`: an earlier write has not answered, so its text is written again.
    pub fn flush(
        &mut self,
        text: &str,
        unconfirmed: bool,
        write: impl FnOnce(String) -> Result<(), String>,
    ) -> Result<(), String> {
        self.dirty |= unconfirmed;
        let Some((previous, next)) = self.begin_save(text) else {
            return Ok(());
        };
        write(next).inspect_err(|_| self.save_failed(previous))
    }

    /// The file has `disk` now; `text` is what the editor shows.
    pub fn external(&mut self, disk: &str, text: &str) -> External {
        if disk == self.base {
            self.conflict = None;
            return External::Unchanged;
        }
        if normalize(disk) == text || !self.dirty {
            let same = normalize(disk) == text;
            self.base = disk.to_string();
            self.dirty = false;
            self.conflict = None;
            return if same {
                External::Unchanged
            } else {
                External::Reload(normalize(disk))
            };
        }
        self.conflict = Some(disk.to_string());
        External::Conflict
    }

    /// Drops the editor's changes. Returns the text to show.
    pub fn take_disk(&mut self) -> Option<String> {
        self.base = self.conflict.take()?;
        self.dirty = false;
        Some(normalize(&self.base))
    }

    /// Keeps the editor's text: the next save overwrites the disk version.
    pub fn keep_mine(&mut self) {
        if let Some(disk) = self.conflict.take() {
            self.base = disk;
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_files_stay_crlf_and_opening_is_not_dirty() {
        let mut doc = Document::new("a\r\nb");
        doc.edited("a\nb");
        assert!(!doc.dirty);
        doc.edited("a\nc");
        assert_eq!(
            doc.begin_save("a\nc"),
            Some(("a\r\nb".into(), "a\r\nc".into()))
        );
        assert!(!doc.dirty);
        assert_eq!(doc.begin_save("a\nc"), None);
        doc.save_failed("a\r\nb".into());
        assert!(doc.dirty);
    }

    #[test]
    fn closing_waits_for_the_write_and_keeps_the_text_when_it_fails() {
        let mut doc = Document::new("a");
        doc.edited("b");
        assert_eq!(
            doc.flush("b", false, |_| Err("disco".into())),
            Err("disco".into())
        );
        assert!(doc.dirty);
        assert_eq!(doc.flush("b", false, |_| Ok(())), Ok(()));
        assert!(!doc.dirty);
        // Nothing to write.
        assert_eq!(doc.flush("b", false, |_| Err("no".into())), Ok(()));
        // A write still on its way is not trusted.
        let mut written = None;
        let done = doc.flush("b", true, |text| {
            written = Some(text);
            Err("disco".into())
        });
        assert!(done.is_err() && doc.dirty);
        assert_eq!(written.as_deref(), Some("b"));
    }

    #[test]
    fn external_changes_reload_clean_notes_and_conflict_with_dirty_ones() {
        let mut doc = Document::new("one");
        assert_eq!(doc.external("one", "one"), External::Unchanged);
        assert_eq!(doc.external("two", "one"), External::Reload("two".into()));
        doc.edited("mine");
        assert_eq!(doc.external("three", "mine"), External::Conflict);
        assert_eq!(doc.begin_save("mine"), None);
        doc.keep_mine();
        assert_eq!(
            doc.begin_save("mine"),
            Some(("three".into(), "mine".into()))
        );
        doc.edited("again");
        assert_eq!(doc.external("theirs", "again"), External::Conflict);
        assert_eq!(doc.take_disk(), Some("theirs".into()));
        assert!(!doc.dirty && !doc.in_conflict());
    }
}

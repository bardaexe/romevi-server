// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following the bindings file while the game runs: the launcher writes it when the player
//! changes a key. A text counts once two reads in a row agree, so a file read half written is
//! never applied.

use std::path::Path;

/// The last text read and the text applied.
#[derive(Debug, Default)]
pub struct Watch {
    pending: Option<Option<String>>,
    applied: Option<Option<String>>,
}

impl Watch {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// One read of the file (`None`: there is none). Returns the text to apply now (`Some(None)`:
    /// the file is gone) when it is new and the read before it agreed.
    pub fn step(&mut self, read: Option<String>) -> Option<Option<String>> {
        if self.pending.as_ref() != Some(&read) {
            self.pending = Some(read);
            return None;
        }
        if self.applied.as_ref() == Some(&read) {
            return None;
        }
        self.applied = Some(read.clone());
        Some(read)
    }
}

/// The file's text, `None` when it cannot be read.
#[must_use]
pub fn read(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::{Watch, read};

    #[test]
    fn a_text_is_applied_once_two_reads_agree_and_once_only() {
        let mut watch = Watch::new();
        let text = |s: &str| Some(s.to_owned());
        assert_eq!(watch.step(text("a")), None);
        assert_eq!(watch.step(text("a")), Some(text("a")));
        assert_eq!(watch.step(text("a")), None);
        assert_eq!(watch.step(text("a b")), None, "half written");
        assert_eq!(watch.step(text("a bc")), None);
        assert_eq!(watch.step(text("a bc")), Some(text("a bc")));
        assert_eq!(watch.step(None), None);
        assert_eq!(watch.step(None), Some(None), "the file is gone");
    }

    #[test]
    fn a_file_on_disk_is_read_until_it_is_gone() {
        let path =
            std::env::temp_dir().join(format!("romevi-prompts-watch-{}.ini", std::process::id()));
        std::fs::write(&path, "Shown=keys\n").unwrap();
        let mut watch = Watch::new();
        assert_eq!(watch.step(read(&path)), None);
        assert_eq!(
            watch.step(read(&path)),
            Some(Some("Shown=keys\n".to_owned()))
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(watch.step(read(&path)), None);
        assert_eq!(watch.step(read(&path)), Some(None));
    }
}

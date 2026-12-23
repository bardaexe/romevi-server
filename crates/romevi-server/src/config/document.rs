// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One file of the configuration: read within its size limit, decoded, and parsed as TOML with
//! the place of every key and value.
use super::{problems::Spot, text};
use std::{fs, ops::Range, path::Path, rc::Rc};
use toml::{Spanned, de::DeTable};

/// The largest file read, in bytes.
pub(crate) const MAX_FILE: u64 = 64 * 1024;

/// A file's text and the name its problems carry.
pub(super) struct Document {
    shown: Rc<str>,
    text: String,
}

impl Document {
    /// The file at `path`, called `shown` in its problems; or why it cannot be read.
    pub(super) fn read(path: &Path, shown: &str) -> Result<Self, String> {
        let too_large = || format!("it is over {} KiB", MAX_FILE / 1024);
        let unread = |error: std::io::Error| format!("it could not be read: {error}");
        if fs::metadata(path).map_err(unread)?.len() > MAX_FILE {
            return Err(too_large());
        }
        let bytes = fs::read(path).map_err(unread)?;
        // It may have grown since it was measured.
        if bytes.len() as u64 > MAX_FILE {
            return Err(too_large());
        }
        let text = text::decode(&bytes).map_err(|error| error.to_string())?;
        Ok(Self::of(shown, &text))
    }

    /// A file called `shown` with `text`.
    pub(super) fn of(shown: &str, text: &str) -> Self {
        Self {
            shown: shown.into(),
            text: text.to_owned(),
        }
    }

    /// The whole file, for a problem with no place in it.
    pub(super) fn whole(&self) -> Spot {
        Spot::whole(&self.shown)
    }

    /// The place of byte `offset`.
    pub(super) fn spot(&self, offset: usize) -> Spot {
        let mut end = offset.min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        let before = &self.text[..end];
        let line = before.matches('\n').count() + 1;
        let start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let column = before[start..].chars().count() + 1;
        Spot {
            file: Rc::clone(&self.shown),
            at: Some((line, column)),
        }
    }

    /// The file's root table; or every place it is not TOML, with the parser's words for it
    /// (which never quote the file).
    pub(super) fn parse(&self) -> Result<Spanned<DeTable<'_>>, Vec<(Spot, String)>> {
        let (table, errors) = DeTable::parse_recoverable(&self.text);
        if errors.is_empty() {
            return Ok(table);
        }
        let place = |span: Option<Range<usize>>| match span {
            Some(span) => self.spot(span.start),
            None => self.whole(),
        };
        Err(errors
            .into_iter()
            .map(|error| (place(error.span()), explained(error.message())))
            .collect())
    }
}

/// The parser's `message`, with what it means here where its words do not say it.
fn explained(message: &str) -> String {
    match message {
        "duplicate key" => {
            "this key or [table] is already in the file: each is written once".to_owned()
        }
        "string values must be quoted" => "text is written in quotes".to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(text: &str) -> Document {
        Document::of("server.toml", text)
    }

    #[test]
    fn a_place_is_its_line_and_its_column_in_characters() {
        let document = document("é = 1\r\nname = 2\n");
        assert_eq!(document.spot(0).to_string(), "server.toml:1:1");
        assert_eq!(document.spot(3).to_string(), "server.toml:1:3");
        assert_eq!(document.spot(8).to_string(), "server.toml:2:1");
        assert_eq!(document.spot(999).to_string(), "server.toml:3:1");
    }

    #[test]
    fn every_place_that_is_not_toml_is_said_without_the_file_s_text() {
        let text = "[server]\nlicense_key = romevi_sk_hidden\nname = \nname = \"romevi_sk_hidden\n";
        let errors = document(text).parse().unwrap_err();
        assert!(errors.len() > 1, "{errors:?}");
        assert_eq!(errors[0].0.at.unwrap().0, 2);
        for (_, message) in &errors {
            assert!(!message.contains("hidden"), "{message}");
        }
        let errors = document("[server]\n[server]\n").parse().unwrap_err();
        assert_eq!(errors[0].0.to_string(), "server.toml:2:2");
        assert!(errors[0].1.contains("each is written once"));
    }
}

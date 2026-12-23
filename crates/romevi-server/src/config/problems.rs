// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is wrong with an owner's configuration, each with the file, the line and the column it
//! is at, gathered over all files so an owner sees everything at once. A problem names keys and
//! what they take, never a value: one may be a key or a password.
use std::{fmt, rc::Rc};

/// The most problems shown; the rest are counted.
const MAX_PROBLEMS: usize = 50;
/// A mistyped name at most this many edits from a known name is close to it.
const CLOSE_EDITS: usize = 2;
/// A longer name is close at one edit for every this many of its letters.
const LETTERS_PER_EDIT: usize = 4;

/// A place in a file the owner wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spot {
    /// The file as the owner knows it: its path in the server's folder, with `/`.
    pub(crate) file: Rc<str>,
    /// The line and the column, both from 1, columns counted in characters; none for the file
    /// as a whole.
    pub(crate) at: Option<(usize, usize)>,
}

impl Spot {
    /// `file` as a whole.
    pub(crate) fn whole(file: &str) -> Self {
        Self {
            file: file.into(),
            at: None,
        }
    }
}

impl fmt::Display for Spot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at {
            Some((line, column)) => write!(formatter, "{}:{line}:{column}", self.file),
            None => formatter.write_str(&self.file),
        }
    }
}

/// Everything wrong with the configuration, in the order it was read: one line each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problems(Vec<String>);

impl Problems {
    pub(crate) fn add(&mut self, spot: &Spot, message: impl fmt::Display) {
        self.0.push(format!("{spot}: {message}"));
    }

    /// Whether nothing is wrong.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each problem as `file:line:column: what is wrong`.
    pub fn lines(&self) -> &[String] {
        &self.0
    }
}

impl std::error::Error for Problems {}

impl fmt::Display for Problems {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.0.len();
        let plural = if count == 1 { "" } else { "s" };
        write!(formatter, "{count} problem{plural} in the configuration:")?;
        for line in self.0.iter().take(MAX_PROBLEMS) {
            write!(formatter, "\n  {line}")?;
        }
        if count > MAX_PROBLEMS {
            write!(formatter, "\n  and {} more", count - MAX_PROBLEMS)?;
        }
        Ok(())
    }
}

/// The nearest of `names` to a mistyped one, if any is close.
pub(crate) fn closest(typed: &str, names: impl IntoIterator<Item = String>) -> Option<String> {
    let typed = typed.to_ascii_lowercase();
    names
        .into_iter()
        .map(|name| (distance(&typed, &name), name))
        .filter(|(edits, name)| *edits <= CLOSE_EDITS.max(name.len() / LETTERS_PER_EDIT))
        .min()
        .map(|(_, name)| name)
}

/// How many letters are added, dropped or changed between `a` and `b`.
pub(crate) fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != *cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_are_listed_with_their_places_and_the_rest_counted() {
        let mut problems = Problems::default();
        let mut spot = Spot::whole("server.toml");
        problems.add(&spot, "it is too large");
        assert_eq!(
            problems.to_string(),
            "1 problem in the configuration:\n  server.toml: it is too large"
        );
        spot.at = Some((3, 7));
        for _ in 0..MAX_PROBLEMS {
            problems.add(&spot, "wrong");
        }
        let text = problems.to_string();
        assert!(text.contains("\n  server.toml:3:7: wrong"), "{text}");
        assert!(text.ends_with("\n  and 1 more"), "{text}");
    }

    #[test]
    fn a_close_name_is_found_and_a_far_one_is_not() {
        let names = || ["visibility", "voice"].map(str::to_owned);
        assert_eq!(closest("visiblity", names()).as_deref(), Some("visibility"));
        assert_eq!(closest("Voise", names()).as_deref(), Some("voice"));
        assert_eq!(closest("garage", names()), None);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The names inside a package: each one a plain path below the folder it is unpacked to, on Windows
//! too. A name that breaks a rule refuses the whole package.

use std::collections::BTreeSet;

/// The longest path inside a package, in characters.
pub const MAX_PATH: usize = 240;
/// The most folders a path goes down.
pub const MAX_DEPTH: usize = 16;
/// Characters Windows gives a meaning of its own in a name.
const RESERVED: [char; 8] = ['<', '>', ':', '"', '|', '?', '*', '\\'];
/// Names Windows keeps for devices, whatever follows a dot.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
/// Names it keeps with one digit after them.
const NUMBERED: [&str; 2] = ["com", "lpt"];

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NameProblem {
    #[error("a name in it is empty, or leads out of its folder")]
    Leaves,
    #[error("a name in it is longer than {MAX_PATH} characters or {MAX_DEPTH} folders")]
    TooLong,
    #[error("{0:?} is a name Windows does not allow")]
    Forbidden(String),
    #[error("{0:?} is in it twice, or as a file and a folder")]
    Twice(String),
}

/// Characters that show nothing or turn the text around them: a name may not hide what it is.
fn hidden(letter: char) -> bool {
    letter.is_control()
        || matches!(letter, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_lowercase();
    let mut letters = stem.chars();
    let last = letters.next_back();
    DEVICES.contains(&stem.as_str())
        || (NUMBERED.contains(&letters.as_str())
            && last.is_some_and(|last| matches!(last, '0'..='9' | '¹' | '²' | '³')))
}

/// Check one path, `/` between its parts.
pub fn check(path: &str) -> Result<(), NameProblem> {
    if path.chars().count() > MAX_PATH || path.split('/').count() > MAX_DEPTH {
        return Err(NameProblem::TooLong);
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(NameProblem::Leaves);
        }
        let odd = part.contains(RESERVED)
            || part.chars().any(hidden)
            || part.ends_with(['.', ' '])
            || part.starts_with(' ')
            || is_device(part);
        if odd {
            return Err(NameProblem::Forbidden(part.escape_default().to_string()));
        }
    }
    Ok(())
}

/// The paths of one package, no two the same place on a disk that ignores case.
#[derive(Debug, Default)]
pub struct Paths {
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
}

impl Paths {
    /// Take a file's path, checked against every one before it.
    pub fn file(&mut self, path: &str) -> Result<(), NameProblem> {
        check(path)?;
        let lower = path.to_lowercase();
        for (at, _) in lower.match_indices('/') {
            let folder = &lower[..at];
            if self.files.contains(folder) {
                return Err(NameProblem::Twice(path.to_owned()));
            }
            self.folders.insert(folder.to_owned());
        }
        if self.folders.contains(&lower) || !self.files.insert(lower) {
            return Err(NameProblem::Twice(path.to_owned()));
        }
        Ok(())
    }

    /// Take a folder's path (without the `/` at its end).
    pub fn folder(&mut self, path: &str) -> Result<(), NameProblem> {
        check(path)?;
        let lower = path.to_lowercase();
        let inside_a_file = lower
            .match_indices('/')
            .any(|(at, _)| self.files.contains(&lower[..at]));
        if inside_a_file || self.files.contains(&lower) {
            return Err(NameProblem::Twice(path.to_owned()));
        }
        self.folders.insert(lower);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_path_passes_and_one_that_leaves_or_hides_does_not() {
        for good in [
            "a.ztd",
            "stream/props/bench.zdr",
            "Über/größe.txt",
            "comet.dll",
        ] {
            assert_eq!(check(good), Ok(()), "{good}");
        }
        for bad in [
            "",
            "/a",
            "a/",
            "a//b",
            "../a",
            "a/../b",
            "./a",
            "c:/a",
            "a\\b",
            "a.ztd:b",
            "con",
            "AUX.txt",
            "com1.dll",
            "lpt9",
            "nul .txt",
            "a.",
            "a ",
            " a",
            "a\u{202e}dll.exe",
            "a\0b",
        ] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
        assert_eq!(check(&"a".repeat(MAX_PATH + 1)), Err(NameProblem::TooLong));
        assert_eq!(
            check(&["a"; MAX_DEPTH + 1].join("/")),
            Err(NameProblem::TooLong)
        );
    }

    #[test]
    fn no_two_paths_are_one_place() {
        let mut paths = Paths::default();
        paths.file("stream/A.ztd").unwrap();
        assert!(paths.file("Stream/a.ZTD").is_err());
        assert!(paths.file("stream").is_err());
        assert!(paths.file("stream/a.ztd/b").is_err());
        assert!(paths.folder("stream/a.ztd").is_err());
        paths.folder("stream").unwrap();
        paths.file("stream/b.ztd").unwrap();
    }
}

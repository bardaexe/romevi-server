// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! ROME VI's home and the versions installed in it: `<home>\versions\<version>\`, each a package of
//! its own. A new version is put beside the old one while the game runs and is used at the next
//! start.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Names another home: for a package tried on this PC. What is in it still needs its signature.
pub const HOME_VARIABLE: &str = "ROMEVI_MOD_HOME";
/// The home under the user's local application data.
const HOME: [&str; 2] = ["ROME VI", "mod"];
/// The folder of the installed versions.
const VERSIONS: &str = "versions";

/// The home: the one named, else the user's; none without either.
pub fn home(named: Option<PathBuf>, local: Option<PathBuf>) -> Option<PathBuf> {
    named
        .filter(|path| path.is_absolute())
        .or_else(|| local.map(|local| HOME.iter().fold(local, |path, part| path.join(part))))
}

/// A version's place among others: its numbers, then whether something follows them (`-dev` comes
/// before the release of the same numbers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    numbers: Vec<u64>,
    released: bool,
    text: String,
}

impl Version {
    /// `1.4.0` or `1.4.0-dev.3`; none for a folder of another name.
    pub fn parse(text: &str) -> Option<Self> {
        let (numbers, rest) = match text.split_once('-') {
            Some((numbers, rest)) => (numbers, Some(rest)),
            None => (text, None),
        };
        let numbers = numbers
            .split('.')
            .map(|number| number.parse().ok())
            .collect::<Option<Vec<u64>>>()?;
        Some(Self {
            numbers,
            released: rest.is_none(),
            text: text.to_owned(),
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.numbers
            .cmp(&other.numbers)
            .then(self.released.cmp(&other.released))
            .then_with(|| self.text.cmp(&other.text))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The versions in `home`, the newest first. A link to a folder is none.
pub fn versions(home: &Path) -> Vec<(Version, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(home.join(VERSIONS)) else {
        return Vec::new();
    };
    let mut found: Vec<(Version, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| Some((Version::parse(entry.file_name().to_str()?)?, entry.path())))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_is_the_users_unless_a_full_path_is_named() {
        let local = std::env::temp_dir();
        let users = local.join("ROME VI").join("mod");
        assert_eq!(home(None, Some(local.clone())), Some(users.clone()));
        assert_eq!(
            home(Some("relative".into()), Some(local.clone())),
            Some(users)
        );
        let named = local.join("elsewhere");
        assert_eq!(home(Some(named.clone()), None), Some(named));
        assert_eq!(home(None, None), None);
    }

    #[test]
    fn versions_are_ordered_by_their_numbers_not_their_text() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("0.1.10") > version("0.1.9"));
        assert!(version("0.2") > version("0.1.9"));
        assert!(version("0.2.0") > version("0.2.0-dev.7"));
        assert!(version("0.2.0-dev") > version("0.1.9"));
        assert_eq!(Version::parse("notes"), None);
        assert_eq!(Version::parse("0.2.part"), None);
    }
}

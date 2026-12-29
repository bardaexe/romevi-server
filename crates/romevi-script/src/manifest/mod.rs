// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.toml`: a resource's scripts, files, dependencies and page, its
//! streamed assets' rules (`replace`, `data_files`) and map files (`maps`), its language mode
//! (`compatible_mode`), and words about it for people (docs/design/SCRIPT-API.md, 6). It is
//! data: nothing in it runs. Any other key, or a value of the wrong kind, is an error with its
//! line and what to write instead.

mod error;
mod keys;
mod read;
mod reading;
mod streamed;
mod table;
#[cfg(test)]
mod tests;

pub use error::ManifestError;
pub use keys::{KEYS, List, TAKES, Takes};
pub use read::{DataFile, Manifest, SCRIPT_EXTENSION};

/// The file every resource has.
pub const FILE: &str = "manifest.toml";
/// Names that are not read: a folder with one of them and no [`FILE`] does not start.
/// `manifest.lua` was the manifest of the servers up to build 14.
const NOT_READ: [&str; 2] = ["manifest.lua", "manifest.pluto"];
/// Every name a manifest has or had: a folder with one of them is a resource's.
pub const NAMES: [&str; 3] = [FILE, NOT_READ[0], NOT_READ[1]];
/// How to write the new one.
const HOW: &str = "https://docs.romevi.net/developers/migrating#the-manifest-is-toml";

/// A folder's manifest has this name of [`NOT_READ`]: it does not start until it has a [`FILE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongName(pub &'static str);

impl std::fmt::Display for WrongName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.0;
        write!(
            f,
            "has a {name}, which is not read: write it as {FILE} (scripts = [\"server.lua\"]); see {HOW}"
        )
    }
}

impl std::error::Error for WrongName {}

/// The manifest of a folder whose files `present` answers for: none when it has none, and
/// [`WrongName`] when it has only one of a name that is not read.
pub fn find(present: impl Fn(&str) -> bool) -> Result<Option<&'static str>, WrongName> {
    if present(FILE) {
        return Ok(Some(FILE));
    }
    match NOT_READ.into_iter().find(|name| present(name)) {
        Some(name) => Err(WrongName(name)),
        None => Ok(None),
    }
}

/// What the console says of the other manifests in the folder of the one that is `used`.
pub fn left_beside(used: &str, present: impl Fn(&str) -> bool) -> Vec<String> {
    let others = NAMES.into_iter().filter(|name| *name != used);
    others
        .filter(|name| present(name))
        .map(|name| format!("{name} is not read: {used} is used; delete {name}"))
        .collect()
}

/// Whether `path` is a manifest: a file players never get, whatever a page's patterns match.
pub fn is_manifest(path: &str) -> bool {
    NAMES.iter().any(|name| path.eq_ignore_ascii_case(name))
}

/// The most entries one list takes: a page has no more files.
pub const MAX_ENTRIES: usize = romevi_session::nui::MAX_FILES;
/// The most scripts and data files of a resource; the manifest is the 64th file.
pub const MAX_LISTED: usize = 63;
/// The longest description, author or version, in characters.
pub const MAX_TEXT: usize = 200;

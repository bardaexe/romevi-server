// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.toml`: a resource's scripts, files, dependencies and page, its
//! streamed assets' rules (`replace`, `data_files`) and map files (`maps`), its language mode
//! (`compatible_mode`), and words about it for people (docs/design/SCRIPT-API.md, 6). It is
//! data: nothing in it runs. Any other key, or a value of the wrong kind, is an error with its
//! line and what to write instead.

mod error;
mod keys;
/// The manifest of the servers up to build 14, for one release: how to remove it is in there.
pub mod old;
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
/// A name that is not read: a folder with it alone does not start.
const NOT_READ: &str = "manifest.pluto";
/// Every name a manifest has or had: a folder with one of them is a resource's.
pub const NAMES: [&str; 3] = [FILE, old::FILE, NOT_READ];

/// A folder's manifest is called [`NOT_READ`]: it does not start until it has a [`FILE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongName;

impl std::fmt::Display for WrongName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "has a {NOT_READ}, which is not read: write it as {FILE} (scripts = [\"server.lua\"])"
        )
    }
}

impl std::error::Error for WrongName {}

/// The manifest of a folder whose files `present` answers for: none when it has none, and
/// [`WrongName`] when it has only one of the name that is not read.
pub fn find(present: impl Fn(&str) -> bool) -> Result<Option<&'static str>, WrongName> {
    let read = [FILE, old::FILE].into_iter().find(|name| present(name));
    match read {
        None if present(NOT_READ) => Err(WrongName),
        read => Ok(read),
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

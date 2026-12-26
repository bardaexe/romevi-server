// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.pluto` (or `manifest.lua`): a resource's scripts, files, dependencies and page, its
//! streamed assets' rules (`replace`, `data_files`) and map files (`maps`), its language mode
//! (`compatible_mode`), and words about it for people (docs/design/SCRIPT-API.md, 6); any other
//! key is an error that names it and its line.

mod error;
mod install;
mod keys;
mod read;
mod reading;
mod streamed;
#[cfg(test)]
mod tests;

pub use error::ManifestError;
use error::*;
use install::*;
use keys::*;
pub use read::{DataFile, Manifest, SCRIPT_EXTENSIONS};
use reading::*;

/// The file every resource has.
pub const FILE: &str = "manifest.pluto";
/// Its name from before Pluto, read the same way when `manifest.pluto` is not there.
pub const FILE_BEFORE: &str = "manifest.lua";

/// A folder holds both manifests: it does not start (an edit to the one not read would do
/// nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Both;

impl std::fmt::Display for Both {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "has both {FILE} and {FILE_BEFORE}: delete one")
    }
}

impl std::error::Error for Both {}

/// The manifest of a folder whose files `present` answers for: `manifest.pluto`, else
/// `manifest.lua`, none when neither is there, and [`Both`] when both are.
pub fn find(present: impl Fn(&str) -> bool) -> Result<Option<&'static str>, Both> {
    match (present(FILE), present(FILE_BEFORE)) {
        (true, true) => Err(Both),
        (true, false) => Ok(Some(FILE)),
        (false, true) => Ok(Some(FILE_BEFORE)),
        (false, false) => Ok(None),
    }
}

/// Whether `path` is a manifest's name, either of them.
pub fn is_manifest(path: &str) -> bool {
    path == FILE || path == FILE_BEFORE
}

/// The most entries one call of a list key takes.
const ENTRIES: usize = 64;
/// The most scripts and data files of a resource; the manifest is the 64th file.
const FILES: usize = 63;
/// The longest description, author or version, in characters.
const TEXT: usize = 200;

/// The lists a manifest fills, each with its singular form (`script 'a.lua'`).
const LISTS: [(&str, &str); 5] = [
    ("scripts", "script"),
    ("files", "file"),
    ("dependencies", "dependency"),
    ("replace", "replace"),
    ("maps", "map"),
];

/// The key of Pluto's compatible mode, and its two values.
const COMPATIBLE_MODE: &str = "compatible_mode";
const ON: &str = "on";
const OFF: &str = "off";

/// The keys that take a line of text for people.
const TEXTS: [&str; 3] = ["description", "author", "version"];

/// Every key a manifest has.
pub const KEYS: [&str; 23] = [
    "permissions",
    "replace",
    "data_files",
    "data_file",
    "maps",
    "map",
    "scripts",
    "script",
    "files",
    "file",
    "dependencies",
    "dependency",
    "ui_page",
    "ui_sites",
    "ui_site",
    "dui_pages",
    "dui_page",
    "gfx_movies",
    "gfx_movie",
    "description",
    "author",
    "version",
    "compatible_mode",
];

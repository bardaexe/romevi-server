// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.lua`: a resource's scripts, files, dependencies and page, its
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
pub use read::{DataFile, Manifest, SCRIPT_EXTENSION};
use reading::*;

/// The file every resource has.
pub const FILE: &str = "manifest.lua";
/// A name that is not read: a folder with it alone does not start.
pub const RENAMED: &str = "manifest.pluto";

/// A folder's manifest is called [`RENAMED`]: it does not start until the file is renamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongName;

impl std::fmt::Display for WrongName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "has a {RENAMED}, which is not read: rename it to {FILE}")
    }
}

impl std::error::Error for WrongName {}

/// The manifest of a folder whose files `present` answers for: none when it has none, and
/// [`WrongName`] when it has only one of the name that is not read.
pub fn find(present: impl Fn(&str) -> bool) -> Result<Option<&'static str>, WrongName> {
    match (present(FILE), present(RENAMED)) {
        (true, _) => Ok(Some(FILE)),
        (false, true) => Err(WrongName),
        (false, false) => Ok(None),
    }
}

/// Whether `path` is a manifest's name.
pub fn is_manifest(path: &str) -> bool {
    path == FILE
}

/// The most entries one call of a list key takes.
const ENTRIES: usize = 64;
/// The most scripts and data files of a resource; the manifest is the 64th file.
const FILES: usize = 63;
/// The longest description, author or version, in characters.
const TEXT: usize = 200;

/// The lists a manifest fills, each with its singular form (`script 'a.lua'`).
const LISTS: [(&str, &str); 6] = [
    ("scripts", "script"),
    ("files", "file"),
    ("dependencies", "dependency"),
    ("replace", "replace"),
    ("maps", "map"),
    ("needs_mods", "needs_mod"),
];

/// The key of Pluto's compatible mode, and its two values.
const COMPATIBLE_MODE: &str = "compatible_mode";
const ON: &str = "on";
const OFF: &str = "off";

/// The keys that take a line of text for people.
const TEXTS: [&str; 3] = ["description", "author", "version"];

/// Every key a manifest has.
pub const KEYS: [&str; 25] = [
    "permissions",
    "replace",
    "data_files",
    "data_file",
    "maps",
    "map",
    "needs_mods",
    "needs_mod",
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

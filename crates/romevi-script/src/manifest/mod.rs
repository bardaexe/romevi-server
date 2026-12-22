// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.lua`: a resource's scripts, files, dependencies and page, its streamed assets'
//! rules (`replace`, `data_files`) and map files (`maps`), and words about it for people. Eleven
//! keys (docs/design/SCRIPT-API.md, 6); any other is an error that names it and its line.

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
pub use read::{DataFile, Manifest};
use reading::*;

/// The file every resource has.
pub const FILE: &str = "manifest.lua";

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

/// The keys that take a line of text for people.
const TEXTS: [&str; 3] = ["description", "author", "version"];

/// Every key a manifest has.
pub const KEYS: [&str; 21] = [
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
];

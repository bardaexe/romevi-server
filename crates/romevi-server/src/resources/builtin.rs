// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources built into the server program: the character creator, `character`, whose
//! source is `builtin/resources/character/` (LGPL-3.0-or-later; its `LICENSE.md`). It runs as a
//! resource held in memory ([`super::Assets`]), first of all, unless the owner turned it off
//! (`set character_creator off`) or a folder of the same name in the resources folder replaces
//! it; `romevi-server export-resource character` writes it out to change it.
use super::catalog::{Assets, Index};
use crate::config::{Setting, Takes, Value, When};
use std::path::{Path, PathBuf};

/// The built-in character creator's name.
pub const CHARACTER: &str = "character";

/// The setting that turns the built-in character creator on or off.
const CHARACTER_CREATOR: &str = "character_creator";
/// Whether the character creator runs when the owner sets nothing.
const DEFAULT_CHARACTER_CREATOR: bool = true;

/// The settings of the built-in resources.
pub(crate) const SETTINGS: &[Setting] = &[Setting {
    name: CHARACTER_CREATOR,
    takes: Takes::Switch,
    default: Value::Switch(DEFAULT_CHARACTER_CREATOR),
    owner: module_path!(),
    when: When::Start,
    variable: false,
}];

/// One file of a built-in resource: its path in the resource, and its bytes.
type File = (&'static str, &'static [u8]);

/// The files of a built-in resource, embedded in the program. The test `the_embedded_files_are_
/// the_folder_s` compares the list with the folder.
macro_rules! embedded {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../builtin/resources/character/",
            $path
        )) as &[u8])),*]
    };
}

/// The character creator's files.
const CHARACTER_FILES: &[File] = embedded![
    "GPL-3.0.txt",
    "LGPL-3.0.txt",
    "LICENSE.md",
    "config.lua",
    "every_style/styles.lua",
    "looks.lua",
    "manifest.lua",
    "pieces.lua",
    "server.lua",
    "sheets.lua",
    "ui/character.css",
    "ui/character.js",
    "ui/demo.js",
    "ui/fonts/barlow-condensed-600-ext.woff2",
    "ui/fonts/barlow-condensed-600.woff2",
    "ui/fonts/barlow-condensed-700-ext.woff2",
    "ui/fonts/barlow-condensed-700.woff2",
    "ui/fonts/barlow-condensed-OFL.txt",
    "ui/icons.js",
    "ui/index.html",
    "ui/sheets/f_blush.webp",
    "ui/sheets/f_brows.webp",
    "ui/sheets/f_face.webp",
    "ui/sheets/f_hair.webp",
    "ui/sheets/f_legs.webp",
    "ui/sheets/f_liner.webp",
    "ui/sheets/f_lips.webp",
    "ui/sheets/f_shadow.webp",
    "ui/sheets/f_shoes.webp",
    "ui/sheets/f_top.webp",
    "ui/sheets/m_beard.webp",
    "ui/sheets/m_blush.webp",
    "ui/sheets/m_brows.webp",
    "ui/sheets/m_face.webp",
    "ui/sheets/m_hair.webp",
    "ui/sheets/m_legs.webp",
    "ui/sheets/m_shoes.webp",
    "ui/sheets/m_tattoochest.webp",
    "ui/sheets/m_tattooleft.webp",
    "ui/sheets/m_tattooneck.webp",
    "ui/sheets/m_tattooright.webp",
    "ui/sheets/m_top.webp",
];

/// The files of the built-in resource `name`; none when there is no such built-in.
pub fn files(name: &str) -> Option<&'static [File]> {
    (name == CHARACTER).then_some(CHARACTER_FILES)
}

/// Whether `convars` (server.cfg's `set` lines) leave the character creator on.
fn character_creator(convars: &[(String, String)]) -> bool {
    convars
        .iter()
        .rev()
        .find(|(name, _)| name == CHARACTER_CREATOR)
        .and_then(|(_, value)| crate::config::switch(value))
        .unwrap_or(DEFAULT_CHARACTER_CREATOR)
}

/// The built-in resources that run on this server, added to `assets` and to the front of
/// `starts`: the character creator, unless `convars` turn it off, or the resources folder
/// `root` or the portal's `assets` hold a resource of the same name (which runs in its place).
/// What was added, for the log.
pub fn add(
    root: &Path,
    convars: &[(String, String)],
    assets: &mut Assets,
    starts: &mut Vec<String>,
) -> Vec<&'static str> {
    if !character_creator(convars)
        || assets.contains_key(CHARACTER)
        || Index::scan(root).resources.contains_key(CHARACTER)
    {
        return Vec::new();
    }
    let files = CHARACTER_FILES
        .iter()
        .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
        .collect();
    assets.insert(CHARACTER.to_owned(), files);
    starts.retain(|name| name != CHARACTER);
    starts.insert(0, CHARACTER.to_owned());
    vec![CHARACTER]
}

/// Write the built-in resource `name` into `folder/name`: the folder must not exist yet. The
/// files written.
pub fn export(name: &str, folder: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let Some(files) = files(name) else {
        anyhow::bail!("there is no built-in resource called `{name}` (there is `{CHARACTER}`)");
    };
    let target = folder.join(name);
    if target.exists() {
        anyhow::bail!(
            "{} is there already; move it away first, so nothing of it is overwritten",
            target.display()
        );
    }
    std::fs::create_dir_all(&target)?;
    let mut written = Vec::new();
    for (path, bytes) in files {
        let file = target.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&file, bytes)?;
        written.push(file);
    }
    Ok(written)
}

#[cfg(test)]
#[path = "builtin_tests.rs"]
mod tests;

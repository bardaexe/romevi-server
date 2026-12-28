// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's manifest (`manifest.lua`) lists, and reading it in a
//! sandbox of its own, always in Pluto's compatible mode: it is a list of keys, and a key's name
//! must never collide with a keyword of a later Pluto.

use super::*;
use crate::sandbox::{INSTRUCTIONS, Sandbox};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, atomic::AtomicUsize};

/// What a resource's manifest lists.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// Scripts (`.lua`), run on the server in this order when the resource starts.
    pub scripts: Vec<String>,
    /// Data files the scripts may read.
    pub files: Vec<String>,
    /// Resources that must run first.
    pub dependencies: Vec<String>,
    /// The page (NUI): an HTML file shown over the game.
    #[serde(default)]
    pub ui_page: Option<String>,
    /// Pages drawn into the world (DUIs): HTML files an in-game function shows on surfaces with
    /// `Dui.Create`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dui_pages: Vec<String>,
    /// Game movies: Scaleform files an in-game function may show over the game with
    /// `Gfx.Create`. The server checks each when the resource starts (`romevi_session::gfx`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gfx_movies: Vec<String>,
    /// With a page: every `files` entry as written, patterns included; the server expands them.
    #[serde(default)]
    pub ui_files: Vec<String>,
    /// The sites on the web its pages may reach, as `nui::check_site` keeps them.
    #[serde(default)]
    pub ui_sites: Vec<String>,
    /// What it wants of players, a name of `permission::NAMES` each, and the reason they read
    /// before they join.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<(String, String)>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// Asset files of `stream/`, by name, allowed to stand in for a stock asset of that name.
    #[serde(default)]
    pub replace: Vec<String>,
    /// Game data files the resource streams, each with the game's name it stands in for.
    #[serde(default)]
    pub data_files: Vec<DataFile>,
    /// Map files: placements the server creates as static objects when the resource starts.
    #[serde(default)]
    pub maps: Vec<String>,
    /// Server mods it does not start without, by their ids in `mods.toml`. It can never add one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs_mods: Vec<String>,
    /// Pluto's compatible mode for every script of the resource (`compatible_mode 'on'`).
    #[serde(default)]
    pub compatible_mode: bool,
    /// Lines that were read but do nothing, each saying where and why.
    #[serde(default, skip)]
    pub notes: Vec<String>,
}

impl Manifest {
    /// Whether it names `name` in `permissions`.
    pub fn wants(&self, name: &str) -> bool {
        self.permissions.iter().any(|(named, _)| named == name)
    }

    /// The manifest `manifest.lua` holding `bytes`.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        Self::parse_file(FILE, bytes)
    }

    /// The manifest `file` (`manifest.lua`) holding `bytes`: errors and
    /// notes name that file.
    pub fn parse_file(file: &'static str, bytes: &[u8]) -> Result<Self, ManifestError> {
        let read = Self::read(bytes, file).map_err(|error| match error {
            Read::Manifest(error) => error,
            Read::Lua(error) => {
                ManifestError::new(None, format!("the manifest could not run: {error}"))
            }
        });
        match read {
            Ok(manifest) => Ok(manifest),
            Err(error) => Err(ManifestError { file, ..error }),
        }
    }

    pub(super) fn read(bytes: &[u8], file: &'static str) -> Result<Self, Read> {
        let sandbox = Sandbox::with_budget(Arc::new(AtomicUsize::new(INSTRUCTIONS)), true)?;
        let shared: Shared = Arc::default();
        install(&sandbox.lua, &shared)?;
        let run = sandbox.exec(bytes, &format!("@{file}"));
        let mut reading = std::mem::take(&mut *locked(&shared)?);
        drop(sandbox);
        if let Some(failure) = reading.failure.take() {
            return Err(Read::Manifest(failure));
        }
        if let Err(error) = run {
            return Err(Read::Manifest(located(&error, file)));
        }
        let dui_pages = std::mem::take(&mut reading.dui_pages);
        let (ui_page, ui_files, ui_sites) = match reading.page.take() {
            Some((page, _)) => (Some(page), reading.ui_files, reading.sites),
            None if !dui_pages.is_empty() => (None, reading.ui_files, reading.sites),
            None => {
                if let Some(refusal) = reading.page_only.take() {
                    return Err(Read::Manifest(refusal));
                }
                (None, Vec::new(), reading.sites)
            }
        };
        let [scripts, files, dependencies, replace, maps, needs_mods] =
            LISTS_READ.map(|name| reading.lists.remove(name).unwrap_or_default());
        let files = scripts_own(files, ui_page.is_some() || !dui_pages.is_empty());
        if let Some(why) = super::streamed::too_many_replaced(replace.len()) {
            return Err(Read::Manifest(ManifestError::new(None, why)));
        }
        let listed = scripts.len() + files.len();
        if listed > FILES {
            return Err(Read::Manifest(ManifestError::new(
                None,
                format!(
                    "it lists {listed} files; a resource has at most {FILES} (the manifest is the 64th)"
                ),
            )));
        }
        let mut text = |name: &str| reading.texts.remove(name);
        Ok(Self {
            scripts,
            files,
            dependencies,
            ui_page,
            dui_pages,
            gfx_movies: reading.gfx_movies,
            ui_files,
            ui_sites,
            permissions: reading.permissions,
            description: text("description"),
            author: text("author"),
            version: text("version"),
            replace,
            data_files: reading.data_files,
            maps,
            needs_mods,
            compatible_mode: reading.compatible.unwrap_or(false),
            notes: reading.notes,
        })
    }
}

/// The lists a manifest gives, in the order [`Manifest::read`] takes them.
const LISTS_READ: [&str; 6] = [
    "scripts",
    "files",
    "dependencies",
    "replace",
    "maps",
    "needs_mods",
];

/// Of the `files` listed, those the scripts may read: in a resource with a page (`paged`) the
/// pictures are the page's, which may have far more than a resource has scripts and data.
fn scripts_own(mut files: Vec<String>, paged: bool) -> Vec<String> {
    files.retain(|file| !(paged && file.ends_with(romevi_session::resource::PICTURE)));
    files
}

/// How a script's and a map file's path ends; a name without it is looked up with it
/// (`require('lib.util')`).
pub const SCRIPT_EXTENSION: &str = ".lua";

/// One entry of `data_files`: a file of the resource and the game's own name it stands in for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataFile {
    /// Its path in the resource.
    pub file: String,
    /// The game's name, lowercase: an archive path without extension (`zion2/handlinginfo`) or a
    /// mount path (`common:/data/dlclist.xml`).
    #[serde(rename = "as")]
    pub game_name: String,
}

pub(super) enum Read {
    Manifest(ManifestError),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Read {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error)
    }
}

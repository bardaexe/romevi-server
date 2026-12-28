// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's manifest (`manifest.toml`) lists.

use super::ManifestError;
use serde::{Deserialize, Serialize};

/// What a resource's manifest lists.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Pluto's compatible mode for every script of the resource (`compatible_mode = true`).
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

    /// The manifest `manifest.toml` holding `bytes`.
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        super::table::read(bytes)
    }

    /// The manifest `file`, the name [`super::find`] gave, holding `bytes`: errors name that
    /// file.
    pub fn parse_file(file: &'static str, bytes: &[u8]) -> Result<Self, ManifestError> {
        match file {
            super::old::FILE => super::old::parse(bytes),
            _ => Self::parse(bytes),
        }
    }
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

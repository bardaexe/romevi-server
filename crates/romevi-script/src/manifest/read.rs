// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource's `manifest.lua` lists, and reading it in a sandbox of its own.

use super::*;
use crate::sandbox::Sandbox;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What a resource's `manifest.lua` lists.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// Lua scripts, run on the server in this order when the resource starts.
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
    /// With a page: the sites on the web it may reach, as `nui::check_site` keeps them.
    #[serde(default)]
    pub ui_sites: Vec<String>,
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
    /// Lines that were read but do nothing, each saying where and why.
    #[serde(default, skip)]
    pub notes: Vec<String>,
}

impl Manifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, ManifestError> {
        Self::read(bytes).map_err(|error| match error {
            Read::Manifest(error) => error,
            Read::Lua(error) => {
                ManifestError::new(None, format!("the manifest could not run: {error}"))
            }
        })
    }

    pub(super) fn read(bytes: &[u8]) -> Result<Self, Read> {
        let sandbox = Sandbox::new()?;
        let shared: Shared = Arc::default();
        install(&sandbox.lua, &shared)?;
        let run = sandbox.exec(bytes, "@manifest.lua");
        let mut reading = std::mem::take(&mut *locked(&shared)?);
        drop(sandbox);
        if let Some(failure) = reading.failure.take() {
            return Err(Read::Manifest(failure));
        }
        if let Err(error) = run {
            return Err(Read::Manifest(located(&error)));
        }
        let dui_pages = std::mem::take(&mut reading.dui_pages);
        let (ui_page, ui_files, ui_sites) = match reading.page.take() {
            Some((page, _)) => (Some(page), reading.ui_files, reading.sites),
            None if !dui_pages.is_empty() => (None, reading.ui_files, reading.sites),
            None => {
                if let Some(refusal) = reading.page_only.take() {
                    return Err(Read::Manifest(refusal));
                }
                if !reading.sites.is_empty() {
                    reading.notes.push(note(
                        reading.sites_at,
                        "`ui_sites` does nothing without `ui_page` or `dui_pages`; ignored"
                            .to_owned(),
                    ));
                }
                (None, Vec::new(), Vec::new())
            }
        };
        let mut list = |name: &str| reading.lists.remove(name).unwrap_or_default();
        let (scripts, files, dependencies) = (list("scripts"), list("files"), list("dependencies"));
        let (replace, maps) = (list("replace"), list("maps"));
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
        let (description, author, version) = (text("description"), text("author"), text("version"));
        Ok(Self {
            scripts,
            files,
            dependencies,
            ui_page,
            dui_pages,
            gfx_movies: reading.gfx_movies,
            ui_files,
            ui_sites,
            description,
            author,
            version,
            replace,
            data_files: reading.data_files,
            maps,
            notes: reading.notes,
        })
    }
}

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

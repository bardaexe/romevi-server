// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What has been read of a manifest so far, each value checked as it comes: the one set of
//! rules, whatever the file it comes from is written in.

use super::keys::{check, check_page_file, near};
use super::streamed::too_many_replaced;
use super::{DataFile, List, MAX_LISTED, MAX_TEXT, Manifest, ManifestError};
use romevi_session::assets::limits::MAX_DATA_FILES;
use romevi_session::{gfx, nui, permission, resource::PICTURE};

/// A name in a list, and the line it is on.
pub(super) struct Entry {
    pub(super) name: String,
    pub(super) line: Option<usize>,
}

#[derive(Default)]
pub(super) struct Reading {
    pub(super) manifest: Manifest,
    /// The first `files` entry only a page may have (a pattern, an image...): refused at
    /// the end unless the manifest has `ui_page` or `dui_pages`.
    page_only: Option<ManifestError>,
}

impl Reading {
    /// Adds `entries` to `list`.
    pub(super) fn list(&mut self, list: List, entries: Vec<Entry>) -> Result<(), ManifestError> {
        for Entry { name, line } in entries {
            let added = match list {
                List::Files => self.file(name, line),
                List::UiSites => self.site(&name),
                List::DuiPages => self.drawn_page(name),
                List::GfxMovies => self.movie(name),
                _ => check(list, &name).map(|()| self.names(list).push(name)),
            };
            added.map_err(|why| ManifestError::new(line, why))?;
        }
        Ok(())
    }

    /// Where the names of `list` are kept.
    fn names(&mut self, list: List) -> &mut Vec<String> {
        let manifest = &mut self.manifest;
        match list {
            List::Scripts => &mut manifest.scripts,
            List::Files => &mut manifest.files,
            List::Dependencies => &mut manifest.dependencies,
            List::NeedsMods => &mut manifest.needs_mods,
            List::DuiPages => &mut manifest.dui_pages,
            List::GfxMovies => &mut manifest.gfx_movies,
            List::UiSites => &mut manifest.ui_sites,
            List::Replace => &mut manifest.replace,
            List::Maps => &mut manifest.maps,
        }
    }

    /// Adds `name` to `list` unless it is there already; whether the list has at most `most` now.
    fn once(&mut self, list: List, name: String, most: usize) -> bool {
        let names = self.names(list);
        if !names.contains(&name) {
            names.push(name);
        }
        names.len() <= most
    }

    /// Every `files` entry may be a page's file; only some are the scripts' data.
    fn file(&mut self, file: String, line: Option<usize>) -> Result<(), String> {
        check_page_file(&file)?;
        self.manifest.ui_files.push(file.clone());
        match check(List::Files, &file) {
            Ok(()) => self.manifest.files.push(file),
            Err(why) => {
                self.page_only
                    .get_or_insert_with(|| ManifestError::new(line, why));
            }
        }
        Ok(())
    }

    fn site(&mut self, site: &str) -> Result<(), String> {
        let site = nui::check_site(site).map_err(|why| format!("in `ui_sites`, {why}"))?;
        if !self.once(List::UiSites, site, nui::MAX_SITES) {
            return Err(format!("a page reaches at most {} sites", nui::MAX_SITES));
        }
        Ok(())
    }

    fn drawn_page(&mut self, page: String) -> Result<(), String> {
        if page.contains("://") {
            return Err(format!(
                "`dui_pages` names `{page}`: a page on the web cannot be drawn into the world; \
                 ship the page's files with the resource"
            ));
        }
        nui::check_path(&page).map_err(|why| format!("in `dui_pages`, {why}"))?;
        if !self.once(List::DuiPages, page, nui::MAX_DUI_PAGES) {
            return Err(format!(
                "a resource draws at most {} pages into the world",
                nui::MAX_DUI_PAGES
            ));
        }
        Ok(())
    }

    fn movie(&mut self, movie: String) -> Result<(), String> {
        gfx::check_name(&movie).map_err(|why| format!("in `gfx_movies`, {why}"))?;
        if !self.once(List::GfxMovies, movie, gfx::limits::MAX_LISTED) {
            return Err(format!(
                "a resource lists at most {} game movies",
                gfx::limits::MAX_LISTED
            ));
        }
        Ok(())
    }

    /// `ui_page`: the resource's page.
    pub(super) fn page(&mut self, page: String) -> Result<(), String> {
        if page.contains("://") {
            return Err(format!(
                "`ui_page` is `{page}`: a page on the web cannot be a resource's page; ship the \
                 page's files with the resource"
            ));
        }
        nui::check_path(&page).map_err(|why| format!("in `ui_page`, {why}"))?;
        self.manifest.ui_page = Some(page);
        Ok(())
    }

    /// `description`, `author` or `version` (`key`).
    pub(super) fn text(&mut self, key: &str, text: String) -> Result<(), String> {
        if text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
            return Err(format!(
                "`{key}` is one line of at most {MAX_TEXT} characters"
            ));
        }
        let manifest = &mut self.manifest;
        let place = match key {
            "description" => &mut manifest.description,
            "author" => &mut manifest.author,
            _ => &mut manifest.version,
        };
        *place = Some(text);
        Ok(())
    }

    /// One of `permissions`: `name`, and the reason players read when it is text.
    pub(super) fn permission(&mut self, name: &str, reason: Option<&str>) -> Result<(), String> {
        if !permission::NAMES.contains(&name) {
            let names = permission::NAMES;
            return Err(match near(name, names) {
                Some(close) => format!("`permissions` has no `{name}` (did you mean `{close}`?)"),
                None => format!("`permissions` has no `{name}`; it has {}", names.join(", ")),
            });
        }
        let Some(reason) = reason.and_then(permission::checked_reason) else {
            return Err(format!(
                "in `permissions`, `{name}` needs its reason in quotes, for the players to read: \
                 one line of 1 to {} characters",
                permission::MAX_REASON
            ));
        };
        if self.manifest.wants(name) {
            return Err(format!("`permissions` names `{name}` twice"));
        }
        let given = (name.to_owned(), reason.to_owned());
        self.manifest.permissions.push(given);
        Ok(())
    }

    /// One of `data_files`: a file of the resource, and the game's name it stands in for.
    pub(super) fn data_file(&mut self, file: String, stands_in: &str) -> Result<(), String> {
        let data_file = DataFile::checked(file, stands_in)?;
        let known = &mut self.manifest.data_files;
        if known.len() >= MAX_DATA_FILES {
            return Err(format!(
                "a resource lists at most {MAX_DATA_FILES} data files"
            ));
        }
        if let Some(twice) = known.iter().find(|k| k.game_name == data_file.game_name) {
            return Err(format!(
                "in `data_files`, `{}` and `{}` both stand in for `{}`",
                twice.file, data_file.file, data_file.game_name
            ));
        }
        known.push(data_file);
        Ok(())
    }

    /// The whole manifest, once every key is read: what depends on more than one of them.
    pub(super) fn finish(self) -> Result<Manifest, ManifestError> {
        let mut manifest = self.manifest;
        if manifest.ui_page.is_some() || !manifest.dui_pages.is_empty() {
            // The pictures are the page's, which may have far more than a resource has scripts
            // and data.
            manifest.files.retain(|file| !file.ends_with(PICTURE));
        } else if let Some(refusal) = self.page_only {
            return Err(refusal);
        } else {
            manifest.ui_files.clear();
        }
        manifest.permissions.sort();
        if let Some(why) = too_many_replaced(manifest.replace.len()) {
            return Err(ManifestError::new(None, why));
        }
        let listed = manifest.scripts.len() + manifest.files.len();
        if listed > MAX_LISTED {
            return Err(ManifestError::new(
                None,
                format!(
                    "it lists {listed} files; a resource has at most {MAX_LISTED} (the manifest is the 64th)"
                ),
            ));
        }
        Ok(manifest)
    }
}

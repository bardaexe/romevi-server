// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own pages, whose files are in this DLL (the profile prompt).

use romevi_nui::ipc::ToHost;
use romevi_session::nui::{UiFile, UiIndex};
use romevi_session::resource::hash;

use super::process::{nui, start};

/// A page of the framework's own, not a resource's: its files are in this DLL, and its server
/// is `BUILTIN_SERVER`, which no server's cache folder is named (those are `s` and hex).
pub struct Builtin {
    /// The name it goes by, as a resource's page would: one no resource takes.
    pub resource: &'static str,
    /// Its files, by path; the first is the page shown.
    pub files: &'static [(&'static str, &'static [u8])],
}

/// The server the framework's own pages are from.
const BUILTIN_SERVER: &str = "romevi";

impl Builtin {
    fn index(&self) -> UiIndex {
        UiIndex {
            page: Some(
                self.files
                    .first()
                    .map(|(path, _)| (*path).to_owned())
                    .unwrap_or_default(),
            ),
            files: self
                .files
                .iter()
                .map(|(path, bytes)| UiFile {
                    path: (*path).to_owned(),
                    size: bytes.len(),
                    hash: hash(bytes),
                })
                .collect(),
            sites: Vec::new(),
            dui_pages: Vec::new(),
        }
    }

    pub(super) fn message(&self) -> ToHost {
        let index = serde_json::to_value(self.index()).unwrap_or_default();
        ToHost::Page {
            resource: self.resource.to_owned(),
            version: hash(index.to_string().as_bytes()),
            server: BUILTIN_SERVER.to_owned(),
            index,
        }
    }

    pub(super) fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| bytes.to_vec())
    }
}

/// Show one of the framework's own pages (starting the host when it is not running). `false`
/// when pages cannot be shown in this game.
pub fn show_builtin(page: &'static Builtin) -> bool {
    if !start() {
        return false;
    }
    let Some(nui) = nui() else { return false };
    let new = nui
        .builtins
        .lock()
        .is_ok_and(|mut builtins| builtins.insert(page.resource, page).is_none());
    if new {
        nui.send(page.message());
    }
    true
}

/// The framework's own page goes, with its focus.
pub fn remove_builtin(resource: &str) {
    let Some(nui) = nui() else { return };
    let removed = nui
        .builtins
        .lock()
        .is_ok_and(|mut builtins| builtins.remove(resource).is_some());
    if !removed {
        return;
    }
    if let Ok(mut focus) = nui.focus.lock() {
        focus.remove(resource);
    }
    nui.refocus();
    nui.send(ToHost::Unload {
        resource: resource.to_owned(),
    });
}

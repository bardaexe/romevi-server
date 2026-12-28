// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The page of the framework's own that shows the apps without a page (`phone.view`): lists,
//! conversations, tabs and a line to write in, in the look of the phone's own apps. It is told the
//! view and the pictures in it, each once, and says what the player did (`phone.act`).

use std::collections::{BTreeSet, VecDeque};

use base64::Engine;
use romevi_nui::ipc::PHONE_VIEW;
use romevi_session::phone::apps::{RowPicture, View};
use serde_json::json;

use crate::pages::host::Builtin;

/// The page's name, as a resource's would be: one no resource takes.
pub(super) const RESOURCE: &str = "__romevi-phone";
/// Its file.
pub(super) const FILE: &str = "index.html";

pub(super) static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(FILE, include_bytes!("../../../assets/phone-list.html"))],
    sites: Vec::new,
    in_phone: true,
};

/// The largest picture of a row, in bytes: with base64's third more it is within one word to the
/// page (`romevi_nui::ipc::MAX_LINE`).
const MAX_ROW_PICTURE: usize = 1024 * 1024;
/// The pictures read and told a frame.
const PICTURES_A_FRAME: usize = 2;

/// What the page was told.
#[derive(Default)]
pub(super) struct List {
    /// The page listens.
    pub(super) ready: bool,
    view: Option<View>,
    told: BTreeSet<RowPicture>,
    waiting: VecDeque<RowPicture>,
}

impl List {
    /// The server's view of the app.
    pub(super) fn show(&mut self, view: View) {
        self.view = Some(view);
        self.tell();
    }

    /// The page is there, for the first time or again: it is told everything.
    pub(super) fn begin(&mut self) {
        self.ready = true;
        self.told.clear();
        self.waiting.clear();
        self.tell();
    }

    fn tell(&mut self) {
        let Some(view) = self.view.as_ref().filter(|_| self.ready) else {
            return;
        };
        for picture in view.rows.iter().filter_map(|row| row.picture.as_ref()) {
            if self.told.insert(picture.clone()) {
                self.waiting.push_back(picture.clone());
            }
        }
        crate::pages::dui::message(PHONE_VIEW, json!({ "view": view }));
    }

    /// One frame: the next pictures, read and told.
    pub(super) fn step(&mut self) {
        for _ in 0..PICTURES_A_FRAME {
            let Some(picture) = self.waiting.pop_front() else {
                return;
            };
            let Some(url) = url(&picture) else {
                tracing::warn!("phone: a picture in a list is not there: {picture:?}");
                continue;
            };
            let word = json!({ "picture": { "of": picture, "url": url } });
            crate::pages::dui::message(PHONE_VIEW, word);
        }
    }
}

/// The picture as the page reads it, its bytes in its address.
fn url(picture: &RowPicture) -> Option<String> {
    match picture {
        RowPicture::Named(name) => crate::platform::phone_apps::picture(name)
            .map(|png| format!("data:image/png;base64,{png}")),
        RowPicture::File { resource, path } => {
            let bytes = crate::pages::host::page_file(resource, path)?;
            let kind = kind(&bytes).filter(|_| bytes.len() <= MAX_ROW_PICTURE)?;
            let text = base64::engine::general_purpose::STANDARD.encode(&bytes);
            Some(format!("data:{kind};base64,{text}"))
        }
    }
}

/// What picture `bytes` are, by how they start.
fn kind(bytes: &[u8]) -> Option<&'static str> {
    /// Where a WebP file names itself, after `RIFF` and its length.
    const WEBP_AT: usize = 8;
    if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"RIFF") && bytes.get(WEBP_AT..)?.starts_with(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(kind(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
        assert_eq!(kind(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(kind(b"RIFF\0"), None);
        assert_eq!(kind(b"<svg>"), None);
    }
}

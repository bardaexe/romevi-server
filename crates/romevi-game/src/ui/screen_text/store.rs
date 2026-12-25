// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/screen_text.rs` (`PICTURE`, `STORED`, the pages put into the store
// in `draw`, `possible`). Changed by the ROME VI contributors, 2026: the pages wait while the
// picture store is not built yet instead of being refused; through the phone's picture store
// (`crate::phone::put_picture`); a file of its own.

//! The drawn pages in the game's picture store, once: each a picture of its own, named
//! [`PICTURE`] and its number, which a sprite names by its key and its texture's hash.

use std::sync::Mutex;

use super::archive;
use crate::image::Image;

/// What the pages are called in the store, before each one's number.
pub const PICTURE: &str = "romevi_screen_text";

/// A page's key in the store and its texture's hash.
pub type Page = (u64, u32);

/// The pages' keys and texture hashes, in page order, or why the store refused them.
static STORED: Mutex<Option<Result<Vec<Page>, String>>> = Mutex::new(None);

/// The pages' keys and texture hashes, put into the store the first time they are asked for once
/// the fonts are drawn; none while the fonts or the store are not ready, or when the store refused
/// them (said once in the log). On the framework's script thread, inside its scope.
pub fn pages(image: &Image) -> Option<Vec<Page>> {
    let mut stored = STORED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if stored.is_none() {
        let atlas = archive::atlas()?;
        if !crate::phone::picture_store_built(image) {
            return None;
        }
        let put: Result<Vec<_>, String> = atlas
            .pages
            .iter()
            .enumerate()
            .map(|(number, page)| {
                let name = format!("{PICTURE}_{number}");
                crate::phone::put_picture(image, &name, atlas.side, atlas.side, page)
            })
            .collect();
        match &put {
            Ok(keys) => {
                tracing::info!("screen text: {} pages are in the picture store", keys.len())
            }
            Err(why) => tracing::warn!("screen text: the picture store refused the pages: {why}"),
        }
        *stored = Some(put);
    }
    stored.as_ref().and_then(|put| put.as_ref().ok()).cloned()
}

/// Whether the store refused the pages.
pub fn refused() -> bool {
    matches!(
        *STORED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
        Some(Err(_))
    )
}

/// One line on the pages.
pub fn status() -> &'static str {
    match *STORED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        Some(Ok(_)) => "the pages are in the picture store",
        Some(Err(_)) => "the picture store refused the pages",
        None => "the pages are not in the picture store yet",
    }
}

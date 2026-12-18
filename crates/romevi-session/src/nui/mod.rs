// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page (NUI): the files a player's game shows as HTML over the game.
//!
//! A resource with `ui_page` or `dui_pages` (pages drawn into the world) has a UI bundle: the
//! pages and every file `files` lists (HTML, CSS, JavaScript, images, fonts...). The server describes it with an index (JSON: the page
//! and each file's path, size and BLAKE3 hash) and sends the index and the files as blobs,
//! each named by its hash (`UI`, `BLOB`, on the connection's files stream: [`crate::files`]). A
//! game keeps them by hash and downloads only what it does not have.

pub mod dui;
mod index;
mod limits;
mod paths;
mod sites;

pub use index::{UiEntry, UiFile, UiIndex};
pub use limits::{
    BLOB_CHUNK, MAX_BUNDLE, MAX_DOWNLOAD, MAX_DUI_PAGES, MAX_FILE, MAX_FILES, MAX_INDEX, MAX_SITES,
};
pub use paths::{check_path, glob, is_glob, mime};
pub use sites::{check_site, site_allows};

#[cfg(test)]
mod tests;

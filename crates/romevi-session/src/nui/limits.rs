// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bounds of a page: how many files, how large, how many sites.

/// The most files one resource's page may use.
pub const MAX_FILES: usize = 2048;
/// The largest single file of a page.
pub const MAX_FILE: usize = 16 * 1024 * 1024;
/// The most one resource's page may weigh, all files together.
pub const MAX_BUNDLE: usize = 64 * 1024 * 1024;
/// The most every running resource's pages may weigh together.
pub const MAX_DOWNLOAD: usize = 256 * 1024 * 1024;
/// The largest index (the list of a page's files).
pub const MAX_INDEX: usize = 1024 * 1024;
/// How many bytes of a blob one `BLOB` request answers with.
pub const BLOB_CHUNK: usize = 256 * 1024;
/// The most sites on the web one page may reach (`ui_sites`).
pub const MAX_SITES: usize = 32;
/// The most pages a resource may draw into the world (`dui_pages`).
pub const MAX_DUI_PAGES: usize = 32;

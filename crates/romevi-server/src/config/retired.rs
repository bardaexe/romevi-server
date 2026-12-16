// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Names older server.cfg files may still have: skipped with a note, or refused with a pointer
//! to the starter file.

/// A server page setting from an older server.cfg: the page is set in the portal now (Manage
/// servers), so the line is skipped with a note instead of stopping the server.
pub(super) fn moved_to_portal(what: &str) {
    warn!(
        "setting",
        "server.cfg: {what} is ignored; set the server's page in the portal under Manage servers"
    );
}

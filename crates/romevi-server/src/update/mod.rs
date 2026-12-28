// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keeping the server on the newest build of its channel.
//!
//! The release workflow numbers every server build (1, 2, 3, ...) and publishes it on the
//! portal's Downloads page, where anyone may read the newest Release build of each system. Dev
//! builds are listed only to a server whose license key's owner has the developer role; any other
//! server set to `sv_updatechannel dev` says so once and follows Release.
//! A server checks that list at start and every few hours ([`Updater`]). With
//! `automatic = true` it downloads a newer build, checks it against the SHA-256 the portal
//! lists and against the package's own `manifest.json`, and unpacks it into `updates/staged`
//! beside the program ([`stage`]). The next start puts it in place ([`apply_staged`]) before
//! anything else runs, then runs the new program ([`run_again`]); with
//! `restart_when_empty = true` the server restarts into it by itself as soon as no player is
//! on. The console command `restart_server` runs the program again the same way ([`run_again`]),
//! so a build staged by then is taken up by that start. A build is never put in place while the
//! server runs, and the owner's `.toml` files,
//! `resources` and `db` are never touched.
//!
//! The container image is updated by pulling a new image, so its server only says when a newer
//! build is out. A server built by hand has no build number and only says which is the newest.
mod apply;
mod check;
mod downloads;
mod options;
mod release;
mod stage;

pub use apply::{apply_staged, run_again, wait_for_earlier_run};
pub use check::{Step, Updater};
pub use downloads::PortalDownloads;
pub use options::{Options, SETTINGS, ThisBuild};
pub use release::{Newest, Release, ReleaseSource};
pub use stage::stage;

use std::path::{Path, PathBuf};

/// The folder beside the program where builds are staged and the replaced files are kept.
pub const FOLDER: &str = "updates";

/// The updates folder of the program at `program`.
pub fn folder(program: &Path) -> PathBuf {
    program
        .parent()
        .map_or_else(|| PathBuf::from(FOLDER), |dir| dir.join(FOLDER))
}

/// The program's file name in a package of `platform`.
pub(crate) fn program_name(platform: &str) -> &'static str {
    if platform == "windows" {
        "romevi-server.exe"
    } else {
        "romevi-server"
    }
}

#[cfg(test)]
mod tests;

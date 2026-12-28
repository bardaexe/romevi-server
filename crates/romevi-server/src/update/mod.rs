// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keeping the server on the newest build of its channel.
//!
//! The release workflow numbers every server build (1, 2, 3, ...) and publishes it on the
//! portal's Downloads page, where anyone may read the newest Release build of each system. Dev
//! builds are listed only to a server whose license key's owner has the developer role; any other
//! server set to `sv_updatechannel dev` says so once and follows Release.
//!
//! Every server installs newer builds; there is no setting against it. A server looks at that list
//! when it starts, and only then ([`Updater`]; again every half hour until one look and its
//! download have succeeded), downloads a newer build whose signature is ROME
//! VI's (`signature`), checks it against the SHA-256 the portal lists and against the package's
//! own `manifest.json`, and unpacks it into `updates/staged` beside the program ([`stage()`]). The
//! new program is then asked whether it can read this server's files ([`Fits`]); if it cannot, the
//! log says why and the server stays as it is. The next start puts the build in place
//! ([`apply_staged`]) before anything else runs; with `restart_when_empty` (on unless the owner
//! turns it off) the server restarts into it by itself as soon as nobody plays or joins. A build
//! that does not come up is taken back, and the one before runs again ([`go_back`]).
//!
//! A build is never put in place while the server runs, and the owner's `.toml` files, `resources`
//! and `db` are never touched. Because a build may be taken back after it opened `db`, no build may
//! change a database so that the one before cannot read it.
//!
//! On Windows a program that runs cannot be replaced and take its own place again, so a published
//! server there runs as two processes: the first one only starts the server, waits for it, and
//! puts builds in place between two runs (the program's `mind` module). On Linux the new program
//! takes over the process.
//!
//! The container image is updated by pulling a new image, so its server only says when a newer
//! build is out; so does one whose folder cannot be written to. A server built by hand has no build
//! number and only says which is the newest.
mod apply;
mod check;
mod downloads;
mod fits;
mod options;
mod release;
pub(crate) mod signature;
mod stage;
mod state;
mod trial;

pub use apply::{MINDED, RESTARTED, apply_staged, run_again, wait_for_earlier_run};
pub use check::{Installed, Step, Updater};
pub use downloads::PortalDownloads;
pub use fits::{ConfigFits, Fits};
pub use options::{Options, SETTINGS, ThisBuild};
pub use release::{Newest, Release, ReleaseSource};
pub use stage::{stage, waiting};
pub use trial::{Start, begin, confirm, go_back, not_its_fault, on_trial};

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
#[cfg(test)]
mod trial_tests;

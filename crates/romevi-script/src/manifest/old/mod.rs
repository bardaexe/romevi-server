// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `manifest.lua`, the manifest of the servers up to build 14: still read for one release, so
//! that no resource stops with the update, and what the console says of it.
//!
//! **To delete with the release after the first one that reads `manifest.toml`**, all of it:
//! this folder; `NAMES`' and `find`'s use of [`FILE`] (then make it a name that is not read, as
//! `manifest.pluto` is) and `Manifest::parse_file`'s; `resources/host/old_manifests.rs` in
//! romevi-server and its field in `Host`; and what `docs/site` says of it (`git grep manifest.lua`:
//! the manifest, migrating, resources, troubleshooting and updating pages).

mod calls;
#[cfg(test)]
mod tests;
mod written;

use super::{Manifest, ManifestError};
use crate::sandbox::{INSTRUCTIONS, Sandbox};
use calls::{Refused, State, install, located};
use std::sync::{Arc, Mutex, atomic::AtomicUsize};
use written::written;

/// The manifest's name up to build 14.
pub const FILE: &str = "manifest.lua";

/// The manifest `manifest.lua` holding `bytes`.
pub(super) fn parse(bytes: &[u8]) -> Result<Manifest, ManifestError> {
    let read = run(bytes).map_err(|refused| match refused {
        Refused::Manifest(error) => error,
        Refused::Lua(error) => {
            ManifestError::new(None, format!("the manifest could not run: {error}"))
        }
    });
    read.map_err(|error| ManifestError {
        file: FILE,
        ..error
    })
}

/// Runs the manifest in a sandbox of its own, always in Pluto's compatible mode: a key's name
/// must never collide with a keyword of a later Pluto.
fn run(bytes: &[u8]) -> Result<Manifest, Refused> {
    let sandbox = Sandbox::with_budget(Arc::new(AtomicUsize::new(INSTRUCTIONS)), true)?;
    let shared: Arc<Mutex<State>> = Arc::default();
    install(&sandbox.lua, &shared)?;
    let ran = sandbox.exec(bytes, &format!("@{FILE}"));
    let state = std::mem::take(&mut *calls::locked(&shared)?);
    drop(sandbox);
    if let Some(failure) = state.failure {
        return Err(Refused::Manifest(failure));
    }
    ran.map_err(|error| Refused::Manifest(located(&error)))?;
    state.reading.finish().map_err(Refused::Manifest)
}

/// What the console says of a resource whose manifest is [`FILE`], with the finished text of
/// the new one.
pub fn advice(manifest: &Manifest) -> String {
    format!(
        "it still has a {FILE}, which only this release reads: the next one does not start the \
         resource. Create a {new} beside it with the text below (your comments are not in it), \
         then delete {FILE}.\n\n{text}",
        new = super::FILE,
        text = written(manifest)
    )
}

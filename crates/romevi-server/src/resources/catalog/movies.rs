// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's game movies (`gfx_movies`): each read and checked when the resource starts, so a
//! movie with script, a compressed one or one over the limits keeps the resource from starting.

use super::{LoadError, Source};
use romevi_script::manifest::Manifest;
use romevi_session::{gfx, resource};

/// The manifest's list a movie is read for, as messages name it.
const LIST: &str = "gfx_movies";

/// Every movie of `manifest`, checked: its path and its hash, in the manifest's order.
pub(super) fn read(
    source: &Source,
    manifest: &Manifest,
) -> Result<Vec<(String, String)>, LoadError> {
    let mut total = 0usize;
    let mut movies = Vec::with_capacity(manifest.gfx_movies.len());
    for path in &manifest.gfx_movies {
        let bytes = source.read(LIST, path)?;
        total += bytes.len();
        if total > gfx::limits::MAX_TOTAL {
            return Err(LoadError::Movie(format!(
                "its game movies weigh more than {} bytes together, the most a resource's may",
                gfx::limits::MAX_TOTAL
            )));
        }
        if let Err(refusal) = gfx::check(&bytes) {
            return Err(LoadError::Movie(format!(
                "its game movie {path} cannot be used: {refusal}"
            )));
        }
        movies.push((path.clone(), resource::hash(&bytes)));
    }
    Ok(movies)
}

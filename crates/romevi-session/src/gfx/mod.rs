// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Game movies: Scaleform files a resource lists (`gfx_movies`) for the game's own player to draw
//! over the game. A movie holds shapes, text fields, fonts and frames, never script: the server
//! refuses one that does not pass [`check`] when its resource starts, and the game checks it again
//! before it loads.

pub mod calls;
pub mod check;
pub mod limits;
mod loaded;

pub use check::{Facts, Refusal, check};
pub use loaded::as_loaded;

#[cfg(test)]
mod tests;

/// Why a path cannot be one of a resource's movies.
pub fn check_name(path: &str) -> Result<(), String> {
    let lower = path.to_ascii_lowercase();
    if !limits::EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
    {
        return Err(format!(
            "`{path}` is not a movie: its name ends in {}",
            limits::EXTENSIONS.join(" or ")
        ));
    }
    crate::nui::check_path(path).map_err(|why| why.to_string())
}

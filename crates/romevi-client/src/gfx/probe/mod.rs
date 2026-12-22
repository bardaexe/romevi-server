// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Scaleform development probe: off unless `ROMEVI_GFX_PROBE` names a movie ([`setting`]).
//! Never on for players: the launcher does not set it.
//!
//! Once the world has been in for a few seconds it loads the movie with the game's loader, makes
//! an instance of its own, puts it in the game's list of movies to draw and, every frame,
//! advances and captures it. Every second it sets `title.text` to a count, and when the movie has
//! a `bar` it sends the bar to a frame (`bar.gotoAndStop`) and reads `bar.currentFrame` back.
//! Each step is written to `framework.log` (`gfx probe: ...`), and every half minute the
//! process's memory, the frames advanced and the game's list of movies. With `cycle` the
//! instance is deleted and made again every five seconds.
//!
//! What the lines mean, and the tests they answer (G1 to G8), is in the probe folder's
//! `HOW-TO.md`. A fault inside the game's player stops the probe where it is.

mod memory;
mod run;
pub(crate) mod setting;

use std::sync::{Mutex, OnceLock};

use romevi_game::image::Image;

use crate::platform::settings;

/// The probe's run, when the variable names a movie.
fn run() -> Option<&'static Mutex<run::Run>> {
    static RUN: OnceLock<Option<Mutex<run::Run>>> = OnceLock::new();
    RUN.get_or_init(|| {
        let value = settings::text(setting::ENV)?;
        let Some(probe) = setting::parse(&value) else {
            tracing::warn!("gfx probe: {} names no movie: {value:?}", setting::ENV);
            return None;
        };
        tracing::warn!("gfx probe on ({}): {probe:?}", setting::ENV);
        if !probe.ignored.is_empty() {
            tracing::warn!("gfx probe: ignored {:?}", probe.ignored);
        }
        Some(Mutex::new(run::Run::new(probe)))
    })
    .as_ref()
}

/// The probe's frame step: nothing unless the probe is on.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope (the frame's tick), where the
/// game's update gathers its movies to draw after the scripts.
pub(crate) unsafe fn tick(in_world: bool) {
    let Some(run) = run() else {
        return;
    };
    if let Ok(mut run) = run.lock() {
        // SAFETY: the caller's promise.
        unsafe { run.tick(Image::get(), in_world) };
    }
}

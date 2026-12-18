// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/live_pause.rs` and `mods/sixm/src/slow_time.rs` (`start`, `stop`, `tick`).
// Changed by the ROME VI contributors, 2026: both are put in from the game image ROME VI
// attached, and one switch (`share`) says whether the world's clock is shared.

//! The game's clock while a session with a server is up: one world, so one clock.
//!
//! A player's game simulates part of the shared world for everyone: its own car, the cars and
//! people the server gave it, the street cells it populates. When that game stops or slows its
//! clock, all of that stops or slows for every other player too. So while the framework says the
//! clock is shared ([`share`]):
//!
//! - the pause menu and the map no longer stop the clock ([`pause`]);
//! - nothing slows time: the quick menu (down on the D-pad), right on the D-pad, a script's
//!   `SET_TIME_SCALE` below 1.0, the focus ability and the camera's slow motion (as at death)
//!   are kept at full speed ([`slow_time`]).
//!
//! The hooks are put in once, at attach, over this build's exact bytes; they do nothing until
//! [`share`] turns them on, and the game pauses and slows as usual again when it turns them off.

pub mod pause;
pub mod slow_time;

#[cfg(test)]
mod tests;

use crate::image::Image;

pub use slow_time::starts_a_hold;

/// What came of putting one of the clock's hooks in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hooked {
    /// Put in now.
    In,
    /// In from before the framework was reloaded, and used again.
    FromBefore,
    /// Not in, and why: the game pauses or slows there as it always does.
    Not(String),
}

impl From<Result<bool, String>> for Hooked {
    fn from(result: Result<bool, String>) -> Self {
        match result {
            Ok(true) => Self::In,
            Ok(false) => Self::FromBefore,
            Err(why) => Self::Not(why),
        }
    }
}

/// Puts the clock's hooks in, over the game the runtime mapped: the pause token's, then the
/// five slow-motion sources'. What came of each, by name. Call once, at attach.
pub fn install(image: &Image) -> Vec<(&'static str, Hooked)> {
    let base = image.base as usize;
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    let mut done = vec![("pause menu and map", pause::start(&read, base).into())];
    for (name, hooked) in slow_time::start(&read, base) {
        done.push((name, hooked.into()));
    }
    done
}

/// Whether the world's clock is shared (a session with a server is up, and this game is in its
/// world): the pause menu and the map then keep it running, and nothing slows it. Each frame.
pub fn share(shared: bool) {
    pause::keep_running(shared);
    slow_time::keep_full_speed(shared);
}

/// Whether the pause hook, and any slow-motion hook, is in.
pub fn active() -> (bool, bool) {
    (pause::active(), slow_time::active())
}

/// The calls for a pause token since the last time this was asked, oldest first: each as
/// `title+0x… (kind N)`, with `, refused` inside the brackets for one the hook refused.
pub fn pause_calls(image: &Image) -> Vec<String> {
    pause::new_calls(image.base as usize)
}

/// Whether a slow-motion source was kept at full speed since the last time this was asked.
pub fn slowing_kept_off() -> bool {
    slow_time::kept_off_since()
}

/// On unload: the game pauses and slows as usual again, unless a new copy says otherwise.
pub fn stop() {
    pause::stop();
    slow_time::stop();
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use crate::guards::kernel::{self, READWRITE};

    /// A page.
    const PAGE: usize = 4096;

    /// A new zeroed page of our own, read and written by the hooks for as long as the game
    /// runs (never freed: a hook may read it at any time); 0 when there is no memory for it.
    pub(super) fn page() -> usize {
        kernel::allocate(PAGE, READWRITE) as usize
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn page() -> usize {
        0
    }
}

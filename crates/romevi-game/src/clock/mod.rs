// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/live_pause.rs` and `mods/sixm/src/slow_time.rs` (`start`, `stop`, `tick`),
// and from its pull request 1 (commit bb9f933): `mods/sixm/src/traffic_lights.rs` (`tick`,
// `unload`). Changed by the ROME VI contributors, 2026: both are put in from the game image
// ROME VI attached, and one switch (`share`) says whether the world's clock is shared; the
// lights' read is pointed at the shared clock the first time the framework has one (`lights`).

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
//! - the traffic lights take their phase from the server's clock, so every game shows the same
//!   light at a junction at the same time ([`lights`]).
//!
//! The hooks are put in once, at attach, over this build's exact bytes; they do nothing until
//! [`share`] turns them on, and the game pauses and slows as usual again when it turns them off.

pub mod lights;
pub mod pause;
pub mod slow_time;

#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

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

/// The traffic lights' clock this frame: the server's (`Some`, its milliseconds, while the
/// clock is shared) or the game timer's own. The first time a server's is given, the lights'
/// read is pointed at a cell of ours: what came of that, then and only then.
pub fn lights(image: &Image, server: Option<u32>) -> Option<Hooked> {
    let base = image.base as usize;
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    let mut started = None;
    if server.is_some() && !LIGHTS_TRIED.swap(true, Ordering::AcqRel) {
        started = Some(lights::start(&read, base, image.size as usize).into());
    }
    lights::keep(&read, base, server);
    started
}

/// Whether the lights' read was tried once already: a build without it is told once.
static LIGHTS_TRIED: AtomicBool = AtomicBool::new(false);

/// Whether the pause hook, and any slow-motion hook, is in.
pub fn active() -> (bool, bool) {
    (pause::active(), slow_time::active())
}

/// The calls for a pause token since the last time this was asked, oldest first: each as
/// `title+0x… (kind N)`, with `, refused` inside the brackets for one the hook refused.
pub fn pause_calls(image: &Image) -> Vec<String> {
    pause::new_calls(image.base as usize)
}

/// A menu refused its token counts as open for this long after it last asked: longer than a slow
/// frame, so what is hidden under it does not flash up.
const MENU_ASKS_FOR: Duration = Duration::from_millis(400);

/// When a menu was last seen asking for a pause token it was refused.
static MENU_ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the pause menu or the map is open while the clock is shared: refused their token, they
/// ask for it again as long as they are open. The map is told by nothing else then, as the pause
/// it would have made is refused.
pub fn menu_open() -> bool {
    let now = Instant::now();
    let mut asked = MENU_ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if pause::asked() {
        *asked = Some(now);
    }
    still_open(*asked, now)
}

/// Whether a menu that last asked at `asked` counts as open at `now`.
fn still_open(asked: Option<Instant>, now: Instant) -> bool {
    asked.is_some_and(|at| now.saturating_duration_since(at) < MENU_ASKS_FOR)
}

/// Whether a slow-motion source was kept at full speed since the last time this was asked.
pub fn slowing_kept_off() -> bool {
    slow_time::kept_off_since()
}

/// On unload: the game pauses and slows as usual again, unless a new copy says otherwise, and
/// the traffic lights read the game timer again.
pub fn stop(image: &Image) {
    pause::stop();
    slow_time::stop();
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    lights::stop(&read, image.base as usize);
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

    /// A new zeroed page of our own at `at` (rounded down to the system's step), for the
    /// traffic lights' clock, never freed; 0 when that place is taken or there is no memory.
    pub(super) fn cell_at(at: usize) -> usize {
        kernel::allocate_at(at, PAGE, READWRITE) as usize
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn page() -> usize {
        0
    }

    pub(super) fn cell_at(_at: usize) -> usize {
        0
    }
}

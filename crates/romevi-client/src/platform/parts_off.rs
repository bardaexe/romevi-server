// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts of ROME VI that are off in this game: a place in the game did not hold the bytes it
//! should, most often because the game runtime changed it first. Nothing is patched there then. The log
//! says why at each; the player is told once, on a server, in words they know.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long the player is told.
const TOLD_FOR: Duration = Duration::from_secs(15);

/// The parts, and since when the player reads of them.
struct Off {
    parts: Vec<&'static str>,
    since: Option<Instant>,
}

impl Off {
    const fn none() -> Self {
        Self {
            parts: Vec::new(),
            since: None,
        }
    }

    fn add(&mut self, part: &'static str) {
        if !self.parts.contains(&part) {
            self.parts.push(part);
        }
    }

    /// The words at `now`; `in_world`: the player is in the server's world.
    fn words(&mut self, in_world: bool, now: Instant) -> Option<[String; 2]> {
        if self.parts.is_empty() || (self.since.is_none() && !in_world) {
            return None;
        }
        let since = *self.since.get_or_insert(now);
        (now.saturating_duration_since(since) < TOLD_FOR).then(|| {
            [
                "With this game runtime these parts of ROME VI are off:".to_owned(),
                self.parts.join(", "),
            ]
        })
    }
}

static OFF: Mutex<Off> = Mutex::new(Off::none());

/// `part` is off in this game: words that finish "these parts are off: ...".
pub(crate) fn add(part: &'static str) {
    if let Ok(mut off) = OFF.lock() {
        off.add(part);
    }
}

/// What the player is told at `now`, for a while from when they see a server's world: not over its
/// loading screen.
pub(crate) fn words(now: Instant) -> Option<[String; 2]> {
    let in_world = super::session::current().is_some_and(|session| session.in_world())
        && !super::join::hides_ui();
    OFF.lock().ok()?.words(in_world, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_is_told_once_in_the_world_and_nothing_when_all_is_on() {
        let now = Instant::now();
        assert_eq!(Off::none().words(true, now), None);
        let mut off = Off::none();
        off.add("key pictures");
        off.add("the phone's apps");
        off.add("key pictures");
        assert_eq!(off.words(false, now), None, "not before the world");
        let words = off.words(true, now).unwrap();
        assert_eq!(words[1], "key pictures, the phone's apps");
        // Out of the world again: the time runs on.
        assert!(off.words(false, now + TOLD_FOR / 2).is_some());
        assert_eq!(off.words(true, now + TOLD_FOR), None);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's body, followed for the money: a new body while alive (a skin a resource gave,
//! the story character back, a model a script set) may hold money of its own, so what its wallet
//! holds is no spend and no earning. For [`BODY_SETTLE`] after the body changed, the money is
//! not watched; then the server's cash and bank are written into the new body, as at a spawn,
//! and nothing is told for the change. Pure: the body is whatever names the player's ped.

use std::time::{Duration, Instant};

/// How long after the player's body changed its money is left alone: the game may give a new
/// body its inventory a moment after the body is the player's. How long it takes needs checking
/// in the game.
pub(super) const BODY_SETTLE: Duration = Duration::from_secs(1);

/// The player's body as last seen, and until when a change of it holds the money back.
#[derive(Debug, Default)]
pub(super) struct BodyWatch<Body> {
    body: Option<Body>,
    until: Option<Instant>,
}

impl<Body: PartialEq> BodyWatch<Body> {
    /// Whether the money may be watched in this frame, the player's body being `body` (none when
    /// it was not read). The first body seen is no change: a spawn is watched from its landing.
    pub(super) fn settled(&mut self, body: Option<Body>, now: Instant) -> bool {
        let Some(body) = body else {
            return false;
        };
        if self.body.as_ref() != Some(&body) {
            if self.body.is_some() {
                self.until = Some(now + BODY_SETTLE);
            }
            self.body = Some(body);
        }
        match self.until {
            Some(until) if now < until => false,
            _ => {
                self.until = None;
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_body_is_watched_at_once() {
        let mut watch = BodyWatch::default();
        let now = Instant::now();
        assert!(watch.settled(Some(1u32), now));
        assert!(watch.settled(Some(1u32), now + BODY_SETTLE / 2));
    }

    #[test]
    fn a_new_body_is_left_alone_until_it_settled() {
        let mut watch = BodyWatch::default();
        let start = Instant::now();
        assert!(watch.settled(Some(1u32), start));
        let changed = start + Duration::from_secs(5);
        assert!(!watch.settled(Some(2), changed));
        assert!(!watch.settled(Some(2), changed + BODY_SETTLE / 2));
        // Another change while it settles starts the wait again.
        let again = changed + BODY_SETTLE / 2;
        assert!(!watch.settled(Some(3), again));
        assert!(!watch.settled(Some(3), changed + BODY_SETTLE));
        assert!(watch.settled(Some(3), again + BODY_SETTLE));
        assert!(watch.settled(Some(3), again + BODY_SETTLE * 2));
    }

    #[test]
    fn no_body_read_is_not_watched_and_no_change() {
        let mut watch = BodyWatch::default();
        let now = Instant::now();
        assert!(watch.settled(Some(1u32), now));
        assert!(!watch.settled(None, now));
        assert!(watch.settled(Some(1), now));
    }
}

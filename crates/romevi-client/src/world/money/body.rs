// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bodies the server gives the player, followed for the money: a skin made or cleared, and a
//! spawn. A new body may hold money of its own, so what its wallet holds is no spend and no
//! earning. For [`BODY_SETTLE`] after the server gave one, the money is not watched; then the
//! server's cash and bank are written into it, and nothing is told for the change. A change of
//! the ped the server did not order holds nothing back. Pure: a body is whatever counts the
//! server's bodies.

use std::time::{Duration, Instant};

/// How long after the player's body changed its money is left alone: the game may give a new
/// body its inventory a moment after the body is the player's. How long it takes needs checking
/// in the game.
pub(super) const BODY_SETTLE: Duration = Duration::from_secs(1);

/// The server's last body as last seen, and until when a change of it holds the money back.
#[derive(Debug, Default)]
pub(super) struct BodyWatch<Body> {
    body: Option<Body>,
    until: Option<Instant>,
}

impl<Body: PartialEq> BodyWatch<Body> {
    /// Whether the money may be watched in this frame, the server's last body being `body`. The
    /// first one seen is no change.
    pub(super) fn settled(&mut self, body: Body, now: Instant) -> bool {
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
        assert!(watch.settled(0u64, now));
        assert!(watch.settled(0u64, now + BODY_SETTLE / 2));
    }

    #[test]
    fn a_new_body_is_left_alone_until_it_settled() {
        let mut watch = BodyWatch::default();
        let start = Instant::now();
        assert!(watch.settled(0u64, start));
        let changed = start + Duration::from_secs(5);
        assert!(!watch.settled(1, changed));
        assert!(!watch.settled(1, changed + BODY_SETTLE / 2));
        // Another change while it settles starts the wait again.
        let again = changed + BODY_SETTLE / 2;
        assert!(!watch.settled(2, again));
        assert!(!watch.settled(2, changed + BODY_SETTLE));
        assert!(watch.settled(2, again + BODY_SETTLE));
        assert!(watch.settled(2, again + BODY_SETTLE * 2));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The limits per address: what one address (an IPv6 /64 network) holds now and the handshakes
//! it started lately, and whether it may start one more. Pure: the time is an argument.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use crate::config::HANDSHAKES_PER_IP;

/// What one address holds: its connections open now, and when its recent handshakes started.
#[derive(Default)]
pub(super) struct PerIp {
    pub(super) connections: usize,
    pub(super) handshakes: VecDeque<Instant>,
}

/// The limits one address is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Allowance {
    /// Connections open at once.
    pub(super) connections: usize,
    /// Handshakes started within [`Allowance::window`].
    pub(super) handshakes: usize,
    /// The window of [`Allowance::handshakes`].
    pub(super) window: Duration,
}

impl PerIp {
    /// Whether the address may start one more handshake at `now` under `allowance`; if so it is
    /// counted (one connection more, one handshake at `now`). Handshakes older than the window
    /// are forgotten first.
    pub(super) fn admit(&mut self, allowance: Allowance, now: Instant) -> bool {
        while self
            .handshakes
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= allowance.window)
        {
            self.handshakes.pop_front();
        }
        if self.connections >= allowance.connections
            || self.handshakes.len() >= allowance.handshakes
        {
            return false;
        }
        self.connections += 1;
        self.handshakes.push_back(now);
        true
    }
}

/// The handshakes one address may start in a window when it may hold `connections` at once:
/// enough to open all of them within one window, and never fewer than the default
/// [`HANDSHAKES_PER_IP`] (a lower connection limit does not slow anyone's joins).
pub(super) fn handshakes_for(connections: usize) -> usize {
    connections.max(HANDSHAKES_PER_IP)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::CONNECTIONS_PER_IP;

    /// The default window, as [`crate::Limits`] has it.
    const WINDOW: Duration = Duration::from_secs(10);

    fn allowance(connections: usize, handshakes: usize) -> Allowance {
        Allowance {
            connections,
            handshakes,
            window: WINDOW,
        }
    }

    #[test]
    fn the_connections_open_at_once_are_capped() {
        let now = Instant::now();
        let mut address = PerIp::default();
        for _ in 0..3 {
            assert!(address.admit(allowance(3, 100), now));
        }
        assert!(!address.admit(allowance(3, 100), now));
        assert_eq!(address.connections, 3);
        address.connections -= 1;
        assert!(address.admit(allowance(3, 100), now));
    }

    #[test]
    fn the_handshakes_are_capped_within_their_window_only() {
        let start = Instant::now();
        let mut address = PerIp::default();
        for _ in 0..2 {
            assert!(address.admit(allowance(100, 2), start));
        }
        let just_before = start + WINDOW - Duration::from_millis(1);
        assert!(!address.admit(allowance(100, 2), just_before));
        assert!(address.admit(allowance(100, 2), start + WINDOW));
        assert_eq!(address.handshakes.len(), 1);
    }

    #[test]
    fn the_handshake_rate_follows_the_connection_limit() {
        assert_eq!(handshakes_for(1), HANDSHAKES_PER_IP);
        assert_eq!(handshakes_for(CONNECTIONS_PER_IP), CONNECTIONS_PER_IP);
        assert_eq!(handshakes_for(4160), 4160);
        // A raised limit can be filled within one window.
        let now = Instant::now();
        let mut address = PerIp::default();
        let raised = allowance(40, handshakes_for(40));
        assert!((0..40).all(|_| address.admit(raised, now)));
        assert!(!address.admit(raised, now));
    }
}

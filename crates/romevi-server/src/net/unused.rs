// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a connection may cost before the server knows who is on it, and when it is unused.
//! Pure: the time is an argument.
//!
//! A connection is known once it holds a seat, a launcher's lease, or showed a sign-in ticket.
//! Until then it is served at most [`UNKNOWN_STREAMS`] streams at once: a launcher asks its
//! questions one stream after another (`PUBLIC`, `AUTH`, then `LAUNCHER`), and a game opens only
//! its control stream before `JOIN` or `RESUME` is answered. A connection with no stream being
//! served for [`UNUSED_LIFE`] is closed: a game always has its control stream open, a launcher
//! its lease stream, and a launcher that only looks dials again for its next look.
use std::time::{Duration, Instant};

/// Streams served at once on a connection not known yet: the one being asked, and room for
/// the two before it whose threads may still be finishing their last answer when the launcher,
/// having read it, opens the next.
pub(crate) const UNKNOWN_STREAMS: usize = 3;

/// How long a connection may go without a stream being served before it is closed: longer than a
/// launcher takes between `PUBLIC` and `AUTH` while the portal answers slowly (it renews its
/// sign-in and asks for a ticket, each up to 20 seconds, and may do both twice).
pub(crate) const UNUSED_LIFE: Duration = Duration::from_secs(90);

/// What the accept loop knows of one connection when it looks for unused ones.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Activity {
    /// The connection's id.
    pub(crate) id: u64,
    /// Streams being served on it now.
    pub(crate) streams: usize,
    /// Since when no stream was served (it connected, or its last stream ended).
    pub(crate) idle_since: Instant,
}

/// Whether one stream more is served on a connection that is `known` (or not) and serves
/// `streams` now.
pub(crate) fn admits_stream(known: bool, streams: usize) -> bool {
    known || streams < UNKNOWN_STREAMS
}

/// The connections of `links` that are unused at `now`: no stream served for [`UNUSED_LIFE`].
pub(crate) fn unused(now: Instant, links: &[Activity]) -> Vec<u64> {
    links
        .iter()
        .filter(|link| {
            link.streams == 0 && now.saturating_duration_since(link.idle_since) >= UNUSED_LIFE
        })
        .map(|link| link.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn activity(id: u64, streams: usize, idle_since: Instant) -> Activity {
        Activity {
            id,
            streams,
            idle_since,
        }
    }

    #[test]
    fn an_unknown_connection_is_served_a_few_streams_at_once() {
        for streams in 0..UNKNOWN_STREAMS {
            assert!(admits_stream(false, streams));
        }
        assert!(!admits_stream(false, UNKNOWN_STREAMS));
        assert!(admits_stream(true, UNKNOWN_STREAMS));
        assert!(admits_stream(true, 10 * UNKNOWN_STREAMS));
    }

    #[test]
    fn a_connection_without_a_stream_for_its_life_is_unused() {
        let start = Instant::now();
        let now = start + UNUSED_LIFE + Duration::from_secs(1);
        let links = [
            activity(1, 0, start),
            activity(2, 0, now - UNUSED_LIFE + Duration::from_secs(1)),
            activity(3, 1, start),
            activity(4, 0, now - UNUSED_LIFE),
        ];
        assert_eq!(unused(now, &links), [1, 4]);
        assert!(unused(start, &links).is_empty());
    }
}

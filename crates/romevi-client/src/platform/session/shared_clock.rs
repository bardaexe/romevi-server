// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's clock as scripts in this game read it (`Timer.ServerNow`): the views' clock,
//! later by half the line's shortest round trip, never running backwards
//! ([`romevi_session::remote::SharedClock`]). The session thread notes the round trips; the
//! frame reads the clock in its view.

use std::time::Duration;

use super::{Session, State};

impl State {
    /// The shared clock at this game's `local` milliseconds; none before the first view.
    pub(super) fn shared_clock_at(&mut self, local: f64) -> Option<u32> {
        let server_now = self.remotes.server_now(local)?;
        Some(self.shared_clock.reckon(server_now))
    }
}

impl Session {
    /// The connection's round trip now, once per synchronisation (the session thread).
    pub(crate) fn round_trip(&self, round_trip: Duration) {
        if let Ok(mut state) = self.lock() {
            state.shared_clock.trip(round_trip);
        }
    }

    /// The shared clock at this game's `local` milliseconds. The frame reads it through
    /// [`Session::frame_view`]; this getter is the reference it is tested against.
    #[cfg(test)]
    pub(super) fn shared_clock_of(&self, local: f64) -> Option<u32> {
        self.lock().ok()?.shared_clock_at(local)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This game's milliseconds the view arrives at, and the server's of the view.
    const ARRIVED: f64 = 1_000.0;
    const SERVER_TIME: u32 = 70_000;
    /// The line's round trip, in milliseconds.
    const TRIP: u64 = 60;

    fn with_view() -> Session {
        let session = Session::default();
        session
            .state
            .lock()
            .unwrap()
            .remotes
            .receive(SERVER_TIME, ARRIVED, &[], &[]);
        session
    }

    #[test]
    fn nothing_before_the_first_view() {
        let session = Session::default();
        session.round_trip(Duration::from_millis(TRIP));
        assert_eq!(session.shared_clock_of(ARRIVED), None);
        assert_eq!(session.frame_view_at(ARRIVED).shared_clock, None);
    }

    #[test]
    fn the_frame_reads_the_views_clock_later_by_half_the_trip() {
        let session = with_view();
        session.round_trip(Duration::from_millis(TRIP));
        let view = session.frame_view_at(ARRIVED + 100.0);
        assert_eq!(view.server_clock, Some(SERVER_TIME + 100));
        assert_eq!(view.shared_clock, Some(SERVER_TIME + 100 + 30));
    }

    #[test]
    fn leaving_the_world_forgets_the_clock() {
        let session = with_view();
        session.round_trip(Duration::from_millis(TRIP));
        assert!(session.shared_clock_of(ARRIVED).is_some());
        session.set_in_world(false);
        assert_eq!(session.shared_clock_of(ARRIVED), None);
        // Back in, a view a little earlier is taken as it is: no trip, no last answer kept.
        session.set_in_world(true);
        let earlier = SERVER_TIME - 100;
        session
            .state
            .lock()
            .unwrap()
            .remotes
            .receive(earlier, ARRIVED, &[], &[]);
        assert_eq!(session.shared_clock_of(ARRIVED), Some(earlier));
    }
}

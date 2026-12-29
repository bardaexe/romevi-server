// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's clock as scripts in a game read it (`Timer.ServerNow`): the same number as on
//! the server at the same moment, as near as this game can tell, and never running backwards.
//!
//! [`Remotes::server_now`](super::Remotes::server_now) carries the newest view's time on from
//! the fastest arrival seen, so it is behind the server by the fastest one-way trip. Half the
//! shortest of the connection's last round trips stands for that trip here: on an even line
//! the two agree within a few milliseconds; a line slower one way than the other shifts the
//! answer by half the difference. Nothing here reads a clock: the caller passes the times in.

use std::collections::VecDeque;
use std::time::Duration;

/// The connection's round trips kept, one a synchronisation: the shortest of them is taken for the
/// line. 0.4 s of them at 40 a second.
pub const TRIPS_KEPT: usize = 16;
/// How far back, in milliseconds, a new reckoning may fall behind the last answer and the clock
/// just stands still until it is passed. Farther back is a new start (a new session, the seat
/// taken back), taken at once.
pub const STAND_STILL_MOST: u32 = 250;

/// The shared clock's state: the round trips heard, and the last answer given.
#[derive(Clone, Debug, Default)]
pub struct SharedClock {
    /// The newest round trips, oldest first, at most [`TRIPS_KEPT`].
    trips: VecDeque<Duration>,
    /// The last answer, in the server's milliseconds (wrapping).
    last: Option<u32>,
}

impl SharedClock {
    /// The connection's round-trip estimate, once per synchronisation.
    pub fn trip(&mut self, round_trip: Duration) {
        if self.trips.len() >= TRIPS_KEPT {
            self.trips.pop_front();
        }
        self.trips.push_back(round_trip);
    }

    /// The shared clock, from the server's clock as the views reckon it now (`server_now`, in
    /// its wrapping milliseconds): later by half the shortest round trip kept, never earlier than
    /// the last answer unless it fell back by more than [`STAND_STILL_MOST`].
    pub fn reckon(&mut self, server_now: u32) -> u32 {
        let reckoned = server_now.wrapping_add(self.half_trip());
        let answer = match self.last {
            Some(last) if behind_by(reckoned, last).is_some_and(|by| by <= STAND_STILL_MOST) => {
                last
            }
            _ => reckoned,
        };
        self.last = Some(answer);
        answer
    }

    /// Forget the trips and the last answer: the session ended or the seat was taken back.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Half the shortest round trip kept, in whole milliseconds; 0 before any.
    fn half_trip(&self) -> u32 {
        let shortest = self.trips.iter().min().copied().unwrap_or_default();
        u32::try_from(shortest.as_millis() / 2).unwrap_or(u32::MAX)
    }
}

/// How many milliseconds `reckoned` is earlier than `last` on the wrapping clock, when it is.
fn behind_by(reckoned: u32, last: u32) -> Option<u32> {
    let ahead = reckoned.wrapping_sub(last) as i32;
    (ahead < 0).then(|| ahead.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trips(milliseconds: &[u64]) -> SharedClock {
        let mut clock = SharedClock::default();
        for trip in milliseconds {
            clock.trip(Duration::from_millis(*trip));
        }
        clock
    }

    #[test]
    fn half_the_shortest_kept_trip_is_added() {
        let mut clock = SharedClock::default();
        assert_eq!(clock.reckon(1_000), 1_000, "no trip heard yet");
        let mut clock = trips(&[80, 40, 60]);
        assert_eq!(clock.reckon(10_000), 10_020);
        // The shortest drops out once eight newer trips are kept.
        for _ in 0..TRIPS_KEPT {
            clock.trip(Duration::from_millis(100));
        }
        assert_eq!(clock.reckon(20_000), 20_050);
    }

    #[test]
    fn the_clock_stands_still_rather_than_going_back() {
        let mut clock = trips(&[40]);
        assert_eq!(clock.reckon(5_000), 5_020);
        // The views' clock settles a little earlier, or a faster trip comes in.
        assert_eq!(clock.reckon(4_990), 5_020);
        clock.trip(Duration::from_millis(10));
        assert_eq!(clock.reckon(5_010), 5_020);
        // Once the reckoning passes the last answer, it goes on from there.
        assert_eq!(clock.reckon(5_030), 5_035);
    }

    #[test]
    fn a_large_step_back_is_a_new_start() {
        let mut clock = trips(&[0]);
        assert_eq!(clock.reckon(60_000), 60_000);
        assert_eq!(clock.reckon(60_000 - STAND_STILL_MOST), 60_000);
        assert_eq!(clock.reckon(60_000 - STAND_STILL_MOST - 1), 59_749);
        assert_eq!(clock.reckon(1_000), 1_000);
    }

    #[test]
    fn it_goes_on_over_the_wrap() {
        let mut clock = trips(&[20]);
        assert_eq!(clock.reckon(u32::MAX - 4), 5);
        assert_eq!(
            clock.reckon(u32::MAX - 9),
            5,
            "back over the wrap: stands still"
        );
        assert_eq!(clock.reckon(10), 20);
    }

    #[test]
    fn clear_forgets_the_trips_and_the_last_answer() {
        let mut clock = trips(&[40]);
        assert_eq!(clock.reckon(9_000), 9_020);
        clock.clear();
        assert_eq!(clock.reckon(8_900), 8_900);
    }
}

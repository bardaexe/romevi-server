// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often each player's game, and each resource about a player, may say something to the
//! anti-cheat.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// What is counted on its own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Lane {
    /// The words of the anti-cheat on the player's PC.
    Notes,
    /// Its questions to the player's PC.
    Asks,
    /// What in-game code did.
    Effects,
    /// What this resource says of the player.
    Reports(String),
}

impl Lane {
    /// How long a count goes on before it starts again.
    fn window(&self) -> Duration {
        match self {
            Self::Notes | Self::Asks | Self::Effects => Duration::from_secs(1),
            Self::Reports(_) => Duration::from_secs(60),
        }
    }
}

/// The counts, each with when it started.
#[derive(Default)]
pub(crate) struct Rates(BTreeMap<(u64, Lane), (Instant, usize)>);

impl Rates {
    /// Whether one more is within `most` in the lane's window at `now`; it counts when it is.
    pub(crate) fn take(&mut self, player: u64, lane: Lane, now: Instant, most: usize) -> bool {
        let window = lane.window();
        let (since, count) = self.0.entry((player, lane)).or_insert((now, 0));
        if now.duration_since(*since) >= window {
            (*since, *count) = (now, 0);
        }
        let within = *count < most;
        *count += usize::from(within);
        within
    }

    /// `player` left for good.
    pub(crate) fn left(&mut self, player: u64) {
        self.0.retain(|(who, _), _| *who != player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_player_and_lane_counts_alone_and_starts_again() {
        let start = Instant::now();
        let mut rates = Rates::default();
        let taken = |rates: &mut Rates, player, lane: Lane, now| {
            let one = |_: &usize| rates.take(player, lane.clone(), now, 2);
            (0..5).filter(one).count()
        };
        assert_eq!(taken(&mut rates, 1, Lane::Notes, start), 2);
        assert_eq!(taken(&mut rates, 1, Lane::Effects, start), 2);
        assert_eq!(taken(&mut rates, 2, Lane::Notes, start), 2);
        let report = || Lane::Reports("shop".into());
        assert_eq!(taken(&mut rates, 1, report(), start), 2);
        let later = start + Duration::from_secs(1);
        assert_eq!(taken(&mut rates, 1, Lane::Notes, later), 2);
        assert_eq!(taken(&mut rates, 1, report(), later), 0);
        rates.left(1);
        assert_eq!(taken(&mut rates, 1, report(), later), 2);
    }
}

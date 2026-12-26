// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds only the server moves (the copies of shared peds, the players' stand-ins) fall when the game that
//! owns them says so, and never by themselves.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Game, native};

/// `SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE`: as the game has it for anyone...
const KNOCKED_OFF_AS_ANYONE: i32 = 0;
/// ...and never.
const NEVER_KNOCKED_OFF: i32 = 1;

/// How long a dead shared ped is shown alive before it is made anew: for a moment the views, played back
/// a little late, still show it on its feet. Only a resource brings one back, so the wait is no matter
/// (players: [`Death`]).
pub(crate) const RISES_AFTER: Duration = Duration::from_millis(500);

/// When the player whose stand-in lies dead here died, in the server's milliseconds (wrapping), or a
/// little later. The word of a death comes ahead of the views, which are played back late: what they
/// show from before it says nothing of the player being alive again.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Death(Option<u32>);

impl Death {
    /// They are shown dead in a state of the server's time `at`.
    pub(crate) fn shown(&mut self, at: Option<u32>) {
        self.0 = at.or(self.0);
    }

    /// Whether they are alive again: shown alive, in a state of the server's time `at`, later than the
    /// death. The first time this is asked is right after the death was told, at the server's `clock`.
    pub(crate) fn over(&mut self, clock: Option<u32>, at: Option<u32>) -> bool {
        let Some(died) = self.0.or(clock) else {
            return false;
        };
        self.0 = Some(died);
        at.is_some_and(|at| at.wrapping_sub(died).cast_signed() > 0)
    }
}

/// Since when a shared ped that lies dead here is shown alive again.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rising(Option<Instant>);

impl Rising {
    /// Whether the ped is made anew: it is shown `alive` at `now`, and has been for
    /// [`RISES_AFTER`].
    pub(crate) fn due(&mut self, alive: bool, now: Instant) -> bool {
        if !alive {
            self.0 = None;
            return false;
        }
        now.saturating_duration_since(*self.0.get_or_insert(now)) >= RISES_AFTER
    }
}

/// Whether `ped` stays on its bike or bicycle whatever it runs into: one this game does not simulate falls
/// off only when the game that does says so.
pub(crate) fn hold_on(game: &Game, ped: &Value, holds: bool) {
    let state = if holds {
        NEVER_KNOCKED_OFF
    } else {
        KNOCKED_OFF_AS_ANYONE
    };
    game.run(
        native!("SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE"),
        &[ped.clone(), json!(state)],
    );
}

/// `ped` may go limp from now on, but not by a player's bump.
pub(crate) fn allow(game: &Game, ped: &Value) {
    game.run(
        native!("SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT"),
        &[ped.clone(), json!(false)],
    );
    game.run(native!("SET_PED_CAN_RAGDOLL"), &[ped.clone(), json!(true)]);
}

/// `ped` is knocked down.
pub(crate) fn fall(game: &Game, ped: &Value) {
    game.run(
        native!("TASK_KNOCKED_OUT"),
        &[ped.clone(), json!(0), json!(false)],
    );
}

/// `ped` gets up. The gentle clearing: the immediate one may free a limp ped's ragdoll while the game
/// still uses it.
pub(crate) fn get_up(game: &Game, ped: &Value) {
    game.run(
        native!("CLEAR_PED_TASKS"),
        &[ped.clone(), json!(false), json!(false)],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_before_the_death_does_not_raise_the_dead() {
        let mut death = Death::default();
        assert!(!death.over(Some(1000), Some(900)), "played back late");
        assert!(
            !death.over(Some(1300), Some(1000)),
            "a bad line: still late"
        );
        assert!(death.over(Some(1301), Some(1001)), "after it, at once");
    }

    #[test]
    fn once_shown_dead_the_next_state_alive_raises_them() {
        let mut death = Death::default();
        assert!(!death.over(Some(1000), Some(900)));
        death.shown(Some(980));
        assert!(!death.over(Some(1100), Some(980)));
        assert!(death.over(Some(1100), Some(990)));
    }

    /// A line `trip` ms long, up to `jitter` ms more, one view in `lost` not arriving, on which a player
    /// dies at each of `deaths` and is alive again at each of `spawns`: when the body here went away for
    /// a living one.
    fn risings(trip: u32, jitter: u32, lost: u32, deaths: &[u32], spawns: &[u32]) -> Vec<u32> {
        use romevi_session::remote::Remotes;
        use romevi_session::{Action, PlayerId, Transform, action};
        const VIEW_EVERY: u32 = 33;
        const FRAME: u32 = 16;
        const END: u32 = 12_000;
        let id = PlayerId::new(2);
        // How much later than `trip` what is sent at `at` comes: any, but always the same.
        let late = |at: u32| at.wrapping_mul(2_654_435_761) >> 16;
        let dead_at = |at: u32| {
            let last = |times: &[u32]| times.iter().copied().filter(|time| *time <= at).max();
            last(deaths) > last(spawns)
        };
        let mut views: Vec<(u32, u32)> = (0..END / VIEW_EVERY)
            .map(|n| n * VIEW_EVERY)
            .filter(|at| lost == 0 || late(*at) % lost != 0)
            .map(|at| (at + trip + late(at) % (jitter + 1), at))
            .collect();
        views.sort_unstable();
        let mut views = views.into_iter().peekable();
        let mut told: Vec<u32> = deaths
            .iter()
            .map(|at| at + trip + late(*at) % (jitter + 1))
            .collect();
        told.sort_unstable();
        let (mut remotes, mut lies, mut newest) = (Remotes::default(), None::<Death>, None);
        let mut risen = Vec::new();
        for now in (0..END).step_by(FRAME as usize) {
            let local = f64::from(now);
            while let Some((_, at)) = views.next_if(|(arrives, _)| *arrives <= now) {
                // A view older than the newest is dropped, as the session does.
                if newest.is_some_and(|newest| at < newest) {
                    continue;
                }
                newest = Some(at);
                let flags = if dead_at(at) { action::DEAD } else { 0 };
                let pose = Transform::new([1.0, 2.0, 3.0], 0.0)
                    .unwrap()
                    .with_action(Action {
                        flags,
                        ..Action::default()
                    });
                remotes.receive(at, local, &[(id, pose.ok())], &[]);
            }
            let shown = remotes.poses(local);
            if let Some((_, pose)) = shown.first() {
                let at = remotes.sampled_at_of(id, local);
                if pose.action().has(action::DEAD) {
                    lies.get_or_insert_default().shown(at);
                } else if let Some(death) = &mut lies
                    && death.over(remotes.server_now(local), at)
                {
                    lies = None;
                    risen.push(now);
                }
            }
            // The orders come after the stand-ins in a frame.
            if told.first().is_some_and(|at| *at <= now) {
                told.remove(0);
                lies.get_or_insert_default();
            }
        }
        risen
    }

    #[test]
    fn a_body_lies_from_its_death_to_the_respawn_on_any_line() {
        for (trip, jitter, lost) in [
            (0, 0, 0),
            (145, 40, 0),
            (300, 150, 0),
            (145, 60, 4),
            (300, 150, 3),
        ] {
            let line = (trip, jitter, lost);
            let risen = risings(trip, jitter, lost, &[3000], &[8000]);
            assert_eq!(risen.len(), 1, "{line:?}: once, {risen:?}");
            let wait = i64::from(risen[0]) - 8000 - i64::from(trip);
            assert!(
                (0..700).contains(&wait),
                "{line:?}: {wait} ms after the respawn"
            );
        }
    }

    #[test]
    fn two_deaths_shortly_after_each_other_are_two_bodies() {
        for (trip, jitter, lost) in [(0, 0, 0), (145, 40, 0), (300, 150, 4)] {
            let risen = risings(trip, jitter, lost, &[3000, 5000], &[4000, 8000]);
            assert_eq!(risen.len(), 2, "{trip} {jitter} {lost}: {risen:?}");
            assert!(
                risen[0] >= 4000 + trip && risen[1] >= 8000 + trip,
                "{risen:?}"
            );
        }
    }

    #[test]
    fn the_server_s_clock_may_wrap() {
        let mut death = Death::default();
        assert!(!death.over(Some(u32::MAX), Some(u32::MAX - 60)));
        assert!(death.over(Some(200), Some(40)));
        assert!(!Death::default().over(None, Some(1)), "no clock yet");
    }

    #[test]
    fn a_dead_one_lies_while_late_views_still_show_its_owner_alive() {
        let start = Instant::now();
        let mut rising = Rising::default();
        assert!(!rising.due(true, start), "a view from before the death");
        assert!(
            !rising.due(false, start + RISES_AFTER / 2),
            "dead there too"
        );
        assert!(!rising.due(true, start + RISES_AFTER * 9), "counted anew");
        assert!(rising.due(true, start + RISES_AFTER * 10), "spawned again");
    }
}

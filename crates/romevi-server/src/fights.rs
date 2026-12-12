//! Health and wanted level as the server keeps them. The owner's decisions:
//!
//! - The server keeps every player's health. A game may report less health
//!   (its own world hurt the player), but more only as fast as
//!   [`REGEN_PER_SECOND`], or all of it after a death (the respawn). A game
//!   that claims more is sent the server's value back.
//! - A wanted level that rises while others who fought recently (aimed or
//!   shot) stand near rises for them too (crimes done together). Each player
//!   keeps their own wanted level otherwise.

use std::time::{Duration, Instant};

use romevi_session::{Combat, PlayerId, Transform, action};

/// How fast health may rise without a respawn.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;
/// Players this near commit crimes together.
pub(crate) const TOGETHER: f32 = 40.0;
/// How recently a player aimed, shot or hit to count as fighting.
pub(crate) const FOUGHT_RECENTLY: Duration = Duration::from_secs(10);
/// How long a wanted level the server raised waits for the game to take it
/// before the game's own report counts again.
pub(crate) const RAISE_WAIT: Duration = Duration::from_secs(10);

/// One player's health and wanted level as the server keeps them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    health: Option<f32>,
    dead: bool,
    seen_at: Option<Instant>,
    pub(crate) wanted: u8,
    /// When the server raised `wanted` above the game's own level.
    raised_at: Option<Instant>,
    fought_at: Option<Instant>,
}

impl Standing {
    /// Take a game's report of its own player. Returns whether the wanted
    /// level rose by the player's own doing.
    pub(crate) fn observe(&mut self, pose: Transform, now: Instant) -> bool {
        let Some(combat) = pose.combat() else {
            return false;
        };
        let flags = pose.action().flags;
        if flags & (action::AIMING | action::SHOOTING) != 0 {
            self.fought_at = Some(now);
        }
        let dead = flags & action::DEAD != 0 || combat.health == 0;
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        let elapsed = self
            .seen_at
            .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
        self.health = Some(match self.health {
            None => reported,
            // The respawn: all of it.
            Some(_) if self.dead && !dead => reported,
            Some(kept) => reported.min(kept + REGEN_PER_SECOND * elapsed),
        });
        self.dead = dead;
        self.seen_at = Some(now);

        let waiting = self
            .raised_at
            .is_some_and(|at| now.saturating_duration_since(at) < RAISE_WAIT);
        let rose = combat.wanted > self.wanted;
        if combat.wanted >= self.wanted || !waiting {
            self.wanted = combat.wanted;
            self.raised_at = None;
        }
        rose
    }

    /// The server's health and wanted level in place of the game's own.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |health| {
            health.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        pose.with_combat(Some(Combat {
            health,
            wanted: self.wanted,
            ..combat
        }))
        .unwrap_or(pose)
    }

    /// At least `level` stars, for the game to take.
    pub(crate) fn raise(&mut self, level: u8, now: Instant) {
        if self.wanted < level {
            self.wanted = level;
            self.raised_at = Some(now);
        }
    }

    pub(crate) fn fought_recently(&self, now: Instant) -> bool {
        self.fought_at
            .is_some_and(|at| now.saturating_duration_since(at) <= FOUGHT_RECENTLY)
    }
}

/// One member with its pose, for crimes done together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted {
    pub(crate) id: PlayerId,
    pub(crate) pose: Option<Transform>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;

    fn pose(at: [f32; 3], health: u16, wanted: u8, flags: u16) -> Transform {
        Transform::new(at, 0.0)
            .unwrap()
            .with_action(Action {
                flags,
                ..Action::default()
            })
            .unwrap()
            .with_combat(Some(Combat {
                wanted,
                weapon: 0,
                health,
                aim: None,
            }))
            .unwrap()
    }

    #[test]
    fn health_rises_only_slowly_except_after_a_respawn() {
        let start = Instant::now();
        let mut standing = Standing::default();
        // Its own world hurt it: 192 left.
        standing.observe(pose([0.0; 3], 192, 0, 0), start);
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            192
        );
        // A game that claims all its health back gets 5 a second.
        standing.observe(pose([0.0; 3], 200, 0, 0), start + Duration::from_secs(1));
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            197
        );
        // Its own world hurting it counts at once.
        standing.observe(pose([0.0; 3], 120, 0, 0), start + Duration::from_secs(2));
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            120
        );
        // Dead, then respawned with all of it.
        standing.observe(
            pose([0.0; 3], 0, 0, action::DEAD),
            start + Duration::from_secs(3),
        );
        standing.observe(pose([0.0; 3], 200, 0, 0), start + Duration::from_secs(4));
        assert_eq!(
            standing
                .apply(pose([0.0; 3], 200, 0, 0))
                .combat()
                .unwrap()
                .health,
            200
        );
    }

    #[test]
    fn a_raised_wanted_level_waits_for_the_game_then_its_report_counts() {
        let start = Instant::now();
        let mut standing = Standing::default();
        assert!(!standing.observe(pose([0.0; 3], 200, 0, 0), start));
        standing.raise(1, start);
        standing.observe(pose([0.0; 3], 200, 0, 0), start + Duration::from_secs(1));
        assert_eq!(standing.wanted, 1);
        // The game took it and its police then raised it further.
        assert!(standing.observe(pose([0.0; 3], 200, 3, 0), start + Duration::from_secs(2)));
        assert_eq!(standing.wanted, 3);
        // Lost the police.
        standing.observe(pose([0.0; 3], 200, 0, 0), start + Duration::from_secs(3));
        assert_eq!(standing.wanted, 0);
        // A game that never takes a raise is believed again after the wait.
        standing.raise(2, start + Duration::from_secs(4));
        standing.observe(pose([0.0; 3], 200, 0, 0), start + Duration::from_secs(15));
        assert_eq!(standing.wanted, 0);
    }
}

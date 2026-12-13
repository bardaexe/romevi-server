//! Health as the server keeps it. A game may report less health (its own world hurt the
//! player), but more only as fast as [`REGEN_PER_SECOND`], or all of it after a death (the
//! respawn). Others are shown the server's value, not the game's own.
//!
//! The server keeps no wanted level: police are off in every game, and what stars mean is the
//! resources' business.

use std::time::Instant;

use romevi_session::{Combat, Transform, action};

/// How fast health may rise without a respawn.
pub(crate) const REGEN_PER_SECOND: f32 = 5.0;

/// One player's health as the server keeps it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    health: Option<f32>,
    dead: bool,
    seen_at: Option<Instant>,
}

impl Standing {
    /// Take a game's report of its own player.
    pub(crate) fn observe(&mut self, pose: Transform, now: Instant) {
        let Some(combat) = pose.combat() else {
            return;
        };
        let dead = pose.action().flags & action::DEAD != 0 || combat.health == 0;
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
    }

    /// The server's health in place of the game's own.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |health| {
            health.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        pose.with_combat(Some(Combat { health, ..combat }))
            .unwrap_or(pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;
    use std::time::Duration;

    fn pose(health: u16, flags: u16) -> Transform {
        Transform::new([0.0; 3], 0.0)
            .unwrap()
            .with_action(Action {
                flags,
                ..Action::default()
            })
            .unwrap()
            .with_combat(Some(Combat {
                weapon: 0,
                health,
                max_health: 200,
                aim: None,
            }))
            .unwrap()
    }

    fn health(standing: &Standing) -> u16 {
        standing.apply(pose(200, 0)).combat().unwrap().health
    }

    #[test]
    fn health_rises_only_slowly_except_after_a_respawn() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let mut standing = Standing::default();
        // Its own world hurt it: 192 left.
        standing.observe(pose(192, 0), start);
        assert_eq!(health(&standing), 192);
        // A game that claims all its health back gets 5 a second.
        standing.observe(pose(200, 0), start + second);
        assert_eq!(health(&standing), 197);
        // Its own world hurting it counts at once.
        standing.observe(pose(120, 0), start + second * 2);
        assert_eq!(health(&standing), 120);
        // Dead, then respawned with all of it.
        standing.observe(pose(0, action::DEAD), start + second * 3);
        standing.observe(pose(200, 0), start + second * 4);
        assert_eq!(health(&standing), 200);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One player's health and fight state as the server keeps it.
use super::{
    DEFAULT_MAX_HEALTH, History, KILL_CREDIT, MAX_SHOTS_PER_SECOND, REGEN_PER_SECOND, SET_GRACE,
};
use romevi_session::{Combat, PlayerId, Transform, action};
use std::time::{Duration, Instant};

/// A death the server declared or a game reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Death {
    pub killer: Option<PlayerId>,
    pub weapon: u32,
    /// The bone the killing blow hit (the game's tag); 0 when none or unknown.
    pub bone: u32,
}

/// One player's health and fight state as the server keeps it. Health is in the game's units
/// (its `Combat::health`, against its own maximum).
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The health the server holds; none until the first report (or after a respawn).
    health: Option<f32>,
    /// The maximum the game last reported.
    max_health: Option<f32>,
    /// Dead, by the server's word or the game's, until a respawn.
    dead: bool,
    /// The server declared the death: the game's reports no longer count.
    declared: bool,
    /// When the last report carrying a combat state came.
    reported: Option<Instant>,
    /// Where the player was, by the server's clock.
    pub(crate) history: History,
    /// Who last hurt the player, with what, and when.
    attacker: Option<(PlayerId, u32, Instant)>,
    /// The current one-second window of shots: when it started and how many it has.
    shots: Option<(Instant, u32)>,
    /// When a resource last set the health.
    set_at: Option<Instant>,
}

impl Standing {
    /// Take the player's own game's report of its character, at `now` (server clock `at` in
    /// milliseconds). Returns the death the game reports, once. While the player is
    /// `invincible` a lower health is not taken: the kept health stays, so a game that has not
    /// applied it yet (or was changed) cannot lower it. A death the game reports still counts.
    pub(crate) fn observe(
        &mut self,
        pose: Transform,
        (now, at): (Instant, u32),
        invincible: bool,
    ) -> Option<Death> {
        self.history.push(at, pose.position());
        let combat = pose.combat()?;
        if combat.max_health > 0 {
            self.max_health = Some(f32::from(combat.max_health));
        }
        let dead = pose.action().has(action::DEAD) || combat.health == 0;
        let elapsed = self.reported.map_or(0.0, |then| {
            now.saturating_duration_since(then).as_secs_f32()
        });
        self.reported = Some(now);
        if self.declared {
            return None;
        }
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        // A resource's set is held until the game has had time to take it up.
        let held = self
            .set_at
            .is_some_and(|set| now.saturating_duration_since(set) < SET_GRACE);
        self.health = Some(match self.health {
            None => reported,
            Some(kept) if !dead && (held || invincible && reported < kept) => kept,
            Some(kept) => reported.min(kept + REGEN_PER_SECOND * elapsed),
        });
        if !dead || self.dead {
            return None;
        }
        self.dead = true;
        let credit = self
            .attacker
            .filter(|(_, _, when)| now.saturating_duration_since(*when) <= KILL_CREDIT);
        Some(Death {
            killer: credit.map(|(killer, _, _)| killer),
            weapon: credit.map_or(0, |(_, weapon, _)| weapon),
            bone: 0,
        })
    }

    /// What others are shown of this player: `pose` with the server's health.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let Some(combat) = pose.combat() else {
            return pose;
        };
        let health = self.health.map_or(combat.health, |kept| {
            kept.round().clamp(0.0, f32::from(u16::MAX)) as u16
        });
        let shown = pose.with_combat(Some(Combat { health, ..combat }));
        let shown = if self.declared {
            shown.and_then(|shown| {
                let mut motion = shown.action();
                motion.flags |= action::DEAD;
                shown.with_action(motion)
            })
        } else {
            shown
        };
        shown.unwrap_or(pose)
    }

    pub(crate) fn dead(&self) -> bool {
        self.dead
    }

    /// `(health, maximum)`, the maximum assumed when no game reported one and the health full
    /// when none is kept.
    pub(crate) fn health(&self) -> (f32, f32) {
        let max = self.max_health.unwrap_or(DEFAULT_MAX_HEALTH);
        (self.health.unwrap_or(max), max)
    }

    /// The server deals `amount` with `weapon`, blamed on `attacker` (none: the world's own
    /// explosion or fire). Returns the health left and whether this killed.
    pub(crate) fn harm(
        &mut self,
        amount: f32,
        attacker: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) -> (f32, bool) {
        let left = (self.health().0 - amount).max(0.0);
        self.health = Some(left);
        // With no one to blame, a death that follows is nobody's kill.
        self.attacker = attacker.map(|who| (who, weapon, now));
        let killed = left <= 0.0 && !self.dead;
        if killed {
            self.dead = true;
            self.declared = true;
        }
        (left, killed)
    }

    /// A resource sets the health, at once and past the regeneration limit. Refused for a dead
    /// player or a value that is not a number.
    pub(crate) fn set(&mut self, health: f32, now: Instant) -> Option<(f32, bool)> {
        if self.dead || !health.is_finite() {
            return None;
        }
        let health = health.clamp(0.0, self.health().1);
        self.health = Some(health);
        self.set_at = Some(now);
        let killed = health <= 0.0;
        if killed {
            self.dead = true;
            self.declared = true;
            self.attacker = None;
        }
        Some((health, killed))
    }

    /// Count a shot; false past [`MAX_SHOTS_PER_SECOND`] in the current one-second window.
    pub(crate) fn shoot(&mut self, now: Instant) -> bool {
        match &mut self.shots {
            Some((start, count))
                if now.saturating_duration_since(*start) < Duration::from_secs(1) =>
            {
                *count = count.saturating_add(1);
                *count <= MAX_SHOTS_PER_SECOND
            }
            _ => {
                self.shots = Some((now, 1));
                true
            }
        }
    }

    /// Spawned again: everything starts over but the maximum health.
    pub(crate) fn respawn(&mut self) {
        *self = Self {
            max_health: self.max_health,
            ..Self::default()
        };
    }
}

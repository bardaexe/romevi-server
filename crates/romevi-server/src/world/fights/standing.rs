// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One player's health, armour and fight state as the server keeps it.
#[cfg(test)]
use super::REGEN_PER_SECOND;
use super::{
    DEFAULT_MAX_HEALTH, History, KILL_CREDIT, MAX_ARMOUR, MAX_SHOTS_PER_SECOND, Rays, SET_GRACE,
    Shown,
};
use crate::world::allowance::Allowance;
use romevi_session::{Combat, PlayerId, Transform, action};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The seconds of fire a player may have saved up when a resource limits a weapon's rate.
const PACE_SECONDS: f32 = 2.0;

/// After a spawn, how long a game may still show its player dead: its last reports from before are
/// on their way, and its player takes a moment to stand up. One that never shows them alive has a
/// dead player after that.
const RISE_GRACE: Duration = Duration::from_secs(3);

/// A death the server declared or a game reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Death {
    pub killer: Option<PlayerId>,
    pub weapon: u32,
    /// The bone the killing blow hit (the game's tag); 0 when none or unknown.
    pub bone: u32,
}

/// What a blow of the server's does: what it leaves and what the armour took.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Dealt {
    /// The health left.
    pub health: f32,
    /// The armour left.
    pub armour: f32,
    /// What the armour took of the blow; the rest came off the health.
    pub from_armour: f32,
    /// Whether this killed.
    pub killed: bool,
}

/// How a blow of `amount` is shared out between `armour` and health: the armour takes it until
/// it is empty, and the rest comes off the health. `(from armour, from health)`.
pub(crate) fn split(amount: f32, armour: f32) -> (f32, f32) {
    let from_armour = amount.clamp(0.0, armour.max(0.0));
    (from_armour, amount - from_armour)
}

/// What a blow of `amount` does to `health` and `armour` (a player's or a shared ped's): the
/// armour takes it first ([`split`]), death comes at 0 health only, and a death takes the
/// armour. `dead`: already dead, so it cannot kill again.
pub(crate) fn deal(amount: f32, (health, armour): (f32, f32), dead: bool) -> Dealt {
    let (from_armour, from_health) = split(amount, armour);
    let health = (health - from_health).max(0.0);
    let killed = health <= 0.0 && !dead;
    Dealt {
        health,
        armour: if killed { 0.0 } else { armour - from_armour },
        from_armour,
        killed,
    }
}

/// One player's health, armour and fight state as the server keeps it. Health and armour are
/// in the game's units (health its `Combat::health`, against its own maximum).
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The health the server holds; none until the first report (or after a respawn).
    health: Option<f32>,
    /// The armour the server holds: 0 until a resource sets it, and again after a death. The
    /// game never reports it.
    armour: f32,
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
    /// The latest shots their game reported.
    pub(crate) rays: Rays,
    /// The weapons their game showed in their hand lately.
    pub(crate) shown: Shown,
    /// How fast each weapon a resource limits was fired lately, and the moment of its last shot
    /// (`seen`): the pellets of one shot are one.
    pace: BTreeMap<u32, (Allowance, u32)>,
    /// When a resource last set the health.
    set_at: Option<Instant>,
    /// Spawned again, and not shown alive by their game yet.
    rising: bool,
    /// When their game first showed them dead since that spawn.
    down_since: Option<Instant>,
}

impl Standing {
    /// Take the player's own game's report of its character, at `now` (server clock `at` in
    /// milliseconds). Returns the death the game reports, once. Health it reports is taken up
    /// only by `regen` a second. While the player is `invincible` a lower health is not taken:
    /// the kept health stays, so a game that has not applied it yet (or was changed) cannot
    /// lower it. A death the game reports still counts.
    pub(crate) fn observe_healing(
        &mut self,
        pose: Transform,
        (now, at): (Instant, u32),
        (invincible, regen): (bool, f32),
    ) -> Option<Death> {
        self.history.push(at, pose.position());
        let combat = pose.combat()?;
        self.shown.note(combat.weapon, now);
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
        if self.rising && dead {
            let since = *self.down_since.get_or_insert(now);
            if now.saturating_duration_since(since) < RISE_GRACE {
                return None;
            }
        }
        self.rising = false;
        let reported = if dead { 0.0 } else { f32::from(combat.health) };
        // A resource's set is held until the game has had time to take it up.
        let held = self
            .set_at
            .is_some_and(|set| now.saturating_duration_since(set) < SET_GRACE);
        self.health = Some(match self.health {
            None => reported,
            Some(kept) if !dead && (held || invincible && reported < kept) => kept,
            Some(kept) => reported.min(kept + regen * elapsed),
        });
        if !dead || self.dead {
            return None;
        }
        self.dead = true;
        self.armour = 0.0;
        let credit = self
            .attacker
            .filter(|(_, _, when)| now.saturating_duration_since(*when) <= KILL_CREDIT);
        Some(Death {
            killer: credit.map(|(killer, _, _)| killer),
            weapon: credit.map_or(0, |(_, weapon, _)| weapon),
            bone: 0,
        })
    }

    /// [`Standing::observe_healing`] at the default rate.
    #[cfg(test)]
    pub(crate) fn observe(
        &mut self,
        pose: Transform,
        when: (Instant, u32),
        invincible: bool,
    ) -> Option<Death> {
        self.observe_healing(pose, when, (invincible, REGEN_PER_SECOND))
    }

    /// Whether a shot with `weapon`, seen at `seen`, is within `per_second`: over a while, as
    /// shots that waited on a bad connection come together.
    pub(crate) fn paced(
        &mut self,
        (weapon, seen): (u32, u32),
        per_second: f32,
        now: Instant,
    ) -> bool {
        let burst = (per_second * PACE_SECONDS).max(1.0);
        let (allowance, last) = self
            .pace
            .entry(weapon)
            .or_insert_with(|| (Allowance::full(burst, now), seen.wrapping_sub(1)));
        if *last == seen {
            return true;
        }
        *last = seen;
        allowance.take((per_second, burst), now)
    }

    /// What others are shown of this player: `pose` with the server's health, and dead when the
    /// server says so, whatever their game still reports.
    pub(crate) fn apply(&self, pose: Transform) -> Transform {
        let shown = match pose.combat() {
            Some(combat) => {
                let health = self.health.map_or(combat.health, |kept| {
                    kept.round().clamp(0.0, f32::from(u16::MAX)) as u16
                });
                pose.with_combat(Some(Combat { health, ..combat }))
            }
            None => Ok(pose),
        };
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

    /// The armour the server holds.
    pub(crate) fn armour(&self) -> f32 {
        self.armour
    }

    /// What a blow of `amount` would do, taken from the armour first ([`deal`]), without
    /// dealing it.
    pub(crate) fn preview(&self, amount: f32) -> Dealt {
        deal(amount, (self.health().0, self.armour), self.dead)
    }

    /// The server deals `amount` with `weapon`, blamed on `attacker` (none: the world's own
    /// explosion or fire): the armour takes it first. Returns what it left and took.
    pub(crate) fn harm(
        &mut self,
        amount: f32,
        attacker: Option<PlayerId>,
        weapon: u32,
        now: Instant,
    ) -> Dealt {
        let dealt = self.preview(amount);
        let took = dealt.health < self.health().0 || dealt.armour < self.armour;
        self.health = Some(dealt.health);
        self.armour = dealt.armour;
        // Only a blow that took health or armour has a part in a death that follows; with no
        // one to blame, that death is nobody's kill.
        if took {
            self.attacker = attacker.map(|who| (who, weapon, now));
        }
        if dealt.killed {
            self.dead = true;
            self.declared = true;
        }
        dealt
    }

    /// A resource sets the armour (at most [`MAX_ARMOUR`]). Refused for a dead player or a
    /// value that is not a number; the armour it keeps otherwise.
    pub(crate) fn set_armour(&mut self, armour: f32) -> Option<f32> {
        if self.dead || !armour.is_finite() {
            return None;
        }
        self.armour = armour.clamp(0.0, MAX_ARMOUR);
        Some(self.armour)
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
            self.armour = 0.0;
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

    /// Spawned again: everything starts over but the maximum health and the armour (a death
    /// took the armour already; a spawn of the living keeps it).
    pub(crate) fn respawn(&mut self) {
        *self = Self {
            max_health: self.max_health,
            armour: self.armour,
            rising: true,
            ..Self::default()
        };
    }
}

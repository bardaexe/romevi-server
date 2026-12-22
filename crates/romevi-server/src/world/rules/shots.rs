// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shot that hit, against what the shooter's game shows of them: the weapon in their hand and
//! where they are; and against what the server gave them (`crate::world::fights::bounds`).
use std::time::Instant;

use romevi_session::{PlayerId, Transform, action};

use crate::world::ammo::{PASSES, PELLETS, Trigger};
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::fights::bounds::{FROM_GAME, SHOT_CHECK};
use crate::world::fights::{
    self, Claim, NEAR_ORIGIN, ORIGIN_SECONDS, Refusal, Shot, ShotRules, weapons,
};
use crate::world::{Moment, World};

/// What was looked at when a player's shot came, hit or miss.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fired {
    /// Within the rate a resource gave the weapon.
    pub(super) paced: bool,
    /// With a weapon their game showed in their hand.
    pub(super) shown: bool,
    /// With a round the server holds.
    pub(super) loaded: bool,
}

/// Whether the player of `pose` sits in a vehicle, whose weapons no pose names.
fn riding(pose: Transform) -> bool {
    pose.ride().is_some() || pose.action().has(action::IN_VEHICLE)
}

/// How fast the player of `pose` moves, in metres a second.
fn speed(pose: Transform) -> f32 {
    let velocity = pose
        .ride()
        .map_or(pose.action().velocity, |ride| ride.velocity);
    fights::distance(velocity, [0.0; 3])
}

impl<L> World<L> {
    /// Count `player`'s shot `claim`, hit or miss.
    pub(super) fn fired(&mut self, player: PlayerId, claim: &Claim, now: Instant) -> Fired {
        let rate = self.fight_rules.limits.rate(claim.weapon);
        let Some(seat) = self.seats.get_mut(&player) else {
            return Fired {
                paced: true,
                shown: true,
                loaded: true,
            };
        };
        let standing = &mut seat.standing;
        let shot = (claim.weapon, claim.seen);
        let paced = rate.is_none_or(|rate| standing.paced(shot, rate, now));
        let shown = claim.weapon == 0 || standing.shown.fires(claim.weapon, now);
        let class = weapons::class(claim.weapon);
        let reports = match class {
            weapons::Class::Shotgun | weapons::Class::Unknown => PELLETS,
            _ => PASSES,
        };
        let trigger = Trigger::Pull(claim.pull, reports);
        let in_hand = !self.pose(player).is_some_and(riding);
        Fired {
            paced,
            shown,
            loaded: class.close()
                || self.spend_round(player, (claim.weapon, trigger), in_hand, now),
        }
    }

    /// Whether a hit of `player`'s that the referee took fits what their game shows and what the
    /// server gave them; what does not is said in `decisions`, and refused as the owner's `rules`
    /// say.
    pub(super) fn shot_fits(
        &mut self,
        decisions: &mut Decisions,
        (player, fired): (PlayerId, Fired),
        shot: &Shot,
        (moment, window): (Moment, u32),
        rules: ShotRules,
    ) -> Result<(), Refusal> {
        if !fired.loaded {
            return Err(Refusal::Rounds);
        }
        if !fired.paced {
            return Err(Refusal::Pace);
        }
        let weapon = shot.weapon;
        // A blow needs no weapon in hand, and the weapon of a vehicle is in no hand.
        let class = weapons::class(weapon);
        let bare = weapon == 0 || class == weapons::Class::Unarmed;
        let pose = self.pose(player);
        let seated = pose.is_some_and(riding);
        if !bare
            && !seated
            && rules.from_game != Check::Off
            && !self.fight_rules.gave(player, weapon)
        {
            let detail =
                || format!("a hit with weapon {weapon:#010x}, which the server did not give");
            if self.found(
                decisions,
                player,
                (FROM_GAME, rules.from_game),
                detail,
                moment.now,
            ) {
                return Err(Refusal::Weapon);
            }
        }
        let rule = (SHOT_CHECK, rules.check);
        if !fired.shown && !class.close() && !seated {
            let detail =
                || format!("a hit with weapon {weapon:#010x}, which was not in their hand");
            if self.found(decisions, player, rule, detail, moment.now) {
                return Err(Refusal::Weapon);
            }
        }
        if let Some(metres) = self.far_origin(player, shot, (moment.clock, window)) {
            let detail = || format!("a hit from {metres:.0} m beside them");
            if self.found(decisions, player, rule, detail, moment.now) {
                return Err(Refusal::Origin);
            }
        }
        Ok(())
    }

    /// How far from `player`, on foot, `shot` left, when that is farther than it does as a rule.
    fn far_origin(&self, player: PlayerId, shot: &Shot, (now, window): (u32, u32)) -> Option<f32> {
        let pose = self.pose(player).filter(|pose| !riding(*pose))?;
        if weapons::class(shot.weapon).close() {
            return None;
        }
        let history = &self.seats.get(&player)?.standing.history;
        let metres = fights::strayed(shot.origin, history, pose.position(), (now, window));
        (metres > NEAR_ORIGIN + speed(pose) * ORIGIN_SECONDS).then_some(metres)
    }

    /// How far from `player` a shot may leave at the most (`Fighter::slack`).
    pub(super) fn origin_slack(&self, player: PlayerId) -> f32 {
        match self.pose(player) {
            Some(pose) if riding(pose) => {
                fights::RIDING_SLACK.max(speed(pose) * ORIGIN_SECONDS + fights::ORIGIN_SLACK)
            }
            _ => fights::ORIGIN_SLACK,
        }
    }
}

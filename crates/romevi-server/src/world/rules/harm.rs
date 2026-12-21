// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Damage to a player, in two steps: what the resources are asked about it (`Player.OnDamaged`,
//! which may refuse it), then the damage dealt. The referee and the blasts take a harm
//! ([`Harm`]); the server deals it once the resources allowed it.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::player_flag::INVINCIBLE;
use romevi_session::order::{Damage, Order};
use serde_json::{Value, json};

use crate::world::World;
use crate::world::decisions::{Decisions, Harm};
use crate::world::fights::{self, Death, FULL_HEALTH_POINTS, part};
use crate::world::roster::Sight;

impl<L: Sight> World<L> {
    /// What the resources are asked about `harm`: the victim's id, and the hit as
    /// `Player.OnDamaged` hands it over, with the health it would leave. None for a victim gone,
    /// dead or invincible, whom it would not hurt.
    pub(crate) fn harm_asked(&self, harm: &Harm) -> Option<(u64, Value)> {
        let seat = self.seats.get(&harm.victim).filter(|seat| {
            seat.left.is_none() && !seat.standing.dead() && seat.condition & INVINCIBLE == 0
        })?;
        let (health, max) = seat.standing.health();
        let amount = amount(harm, max);
        Some((
            harm.victim.get(),
            told(harm, amount, (health - amount).max(0.0)),
        ))
    }

    /// Deal `harm`, which the resources allowed: the victim's health lowered, the games that see
    /// them ordered to show it, and the death if it killed. Nothing for a victim gone, dead or
    /// invincible (made so after the harm was taken).
    pub(crate) fn harm(&mut self, harm: &Harm, now: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        let Some(seat) = self
            .seats
            .get_mut(&harm.victim)
            .filter(|seat| !seat.standing.dead() && seat.condition & INVINCIBLE == 0)
        else {
            return decisions;
        };
        let (_, max) = seat.standing.health();
        let amount = amount(harm, max);
        let (health, killed) = seat.standing.harm(amount, harm.killer, harm.weapon, now);
        self.pose_changed();
        let watchers = self.watchers(harm.victim, harm.other);
        let order = Order::Damage(Damage {
            target: harm.victim.get(),
            attacker: harm.attacker.unwrap_or_default(),
            weapon: harm.weapon,
            damage: amount,
            health,
            dead: killed,
            bone: harm.bone,
            cause: harm.cause,
        });
        decisions.order(watchers, &order);
        if killed {
            fights::died(
                &mut decisions,
                harm.victim,
                Death {
                    killer: harm.killer,
                    weapon: harm.weapon,
                    bone: harm.bone,
                },
                None,
            );
        }
        decisions
    }
}

/// The health `harm` takes from a bar of `max`.
fn amount(harm: &Harm, max: f32) -> f32 {
    harm.points / FULL_HEALTH_POINTS * max
}

/// The hit as resources hear it: `amount` taken, leaving `health`.
fn told(harm: &Harm, amount: f32, health: f32) -> Value {
    json!({
        "attacker": harm.attacker,
        "weapon": harm.weapon,
        "damage": amount,
        "health": health,
        "bone": harm.bone,
        "part": part(harm.bone),
        "cause": harm.cause.map(|cause| cause.as_str()),
    })
}

/// A harm `attacker` (a player's id or a shared ped's) did to player `target` with a weapon's
/// hit, the shooter's game (`claimant`) told too.
pub(crate) fn hit(
    target: PlayerId,
    claimant: PlayerId,
    (attacker, weapon): (u64, u32),
    (points, bone): (f32, u32),
) -> Harm {
    Harm {
        victim: target,
        attacker: Some(attacker),
        killer: Some(PlayerId::new(attacker)),
        weapon,
        points,
        bone,
        cause: None,
        other: claimant,
    }
}

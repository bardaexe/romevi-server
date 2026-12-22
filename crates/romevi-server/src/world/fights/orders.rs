// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the fight referee orders games and tells resources (`romevi:playerDied`,
//! `romevi:playerShot`; damage is put to them before it is dealt, `crate::world::rules::harm`). What resources hear carries the bone hit and the body part the server names from it ([`part`]): the game sends the
//! bone's tag alone, and a part is never taken from it.
//!
//! Orders to games (`romevi_session::order`):
//!
//! - `Order::Damage`: the target's health is now `health` (the game's units); `dead` when it
//!   died; `bone` the game's tag of the bone hit (0: none or unknown); `damage` what the blow
//!   took from armour and health together; a player's `armour` what the server keeps now (0
//!   after a death). Sent to the target's game, the attacker's, and every game that has the
//!   target in view. A resource's `SetPlayerHealth` is ordered the same way, with no attacker
//!   and no damage.
//! - `Order::Refused`: to the shooter, a hit the server did not take, and why
//!   (`fights::Refusal`).
//!
//! A target may be a shared ped (its entity id) and a shot a shared ped's, which its simulating
//! game claims (phase 4, `world::peds`): the same rule, with the ped's own history and health.
//! Shooter and target are in the claiming game's routing bucket (`world::buckets`), or the shot
//! is refused as theirs would be.
//!
//! Resources' orders to a player's own character, given the player's id where a ped's is taken
//! (`resources/peds.rs`), go the same way:
//!
//! - `Order::GiveWeapon`: the game gives its player the weapon (a `WEAPONSPEC_` key) and puts it
//!   in hand.
//! - `Order::Armour`: the game sets its player's armour to the server's: when a resource sets
//!   it (`World::set_player_armour`), and again after each spawn the game confirms.

use super::Death;
use crate::world::decisions::Decisions;
use romevi_session::PlayerId;
use romevi_session::bones;
use romevi_session::order::{Damage, Order};
use romevi_session::resource::Event;
use serde_json::json;

pub(crate) const PLAYER_DIED: &str = "romevi:playerDied";
/// A player's game says its player fired: heard by resources as `Player.OnShot`.
pub(crate) const PLAYER_SHOT: &str = "romevi:playerShot";

/// The body part bone `tag` belongs to, as resources hear it: its name, or null for 0 and any tag
/// that is not one of the ped skeleton's ([`bones::BONES`]).
pub(crate) fn part(tag: u32) -> serde_json::Value {
    bones::part_name(tag).map_or(serde_json::Value::Null, serde_json::Value::from)
}

/// The decisions a death makes: the order to the games (when `watchers` are given: a death
/// the referee declared was ordered with its damage) and the resources' event.
pub(crate) fn died(
    decisions: &mut Decisions,
    player: PlayerId,
    death: Death,
    watchers: Option<Vec<PlayerId>>,
) {
    if let Some(watchers) = watchers {
        let order = Order::Damage(Damage {
            target: player.get(),
            attacker: death.killer.map_or(0, PlayerId::get),
            weapon: death.weapon,
            damage: 0.0,
            health: 0.0,
            dead: true,
            bone: death.bone,
            cause: None,
            armour: Some(0.0),
        });
        decisions.order(watchers, &order);
    }
    if let Ok(event) = Event::new(
        PLAYER_DIED,
        vec![json!({
            "killer": death.killer.map(PlayerId::get),
            "weapon": death.weapon,
            "bone": death.bone,
            "part": part(death.bone),
        })],
    ) {
        decisions.resources.push((player.get(), event));
    }
}

/// Player `shooter`'s game says its player fired `claim` (within the rate, before the hit is
/// judged): the resources' event, with the weapon, the ray and whether the game says it hit.
/// Nothing for a ray that is not finite numbers.
pub(crate) fn shot_fired(decisions: &mut Decisions, shooter: PlayerId, claim: &super::Claim) {
    let finite = |v: [f32; 3]| v.iter().all(|c| c.is_finite());
    if !finite(claim.origin) || !finite(claim.direction) {
        return;
    }
    let (origin, direction) = (claim.origin, claim.direction);
    if let Ok(event) = Event::new(
        PLAYER_SHOT,
        vec![json!({
            "weapon": claim.weapon,
            "x": origin[0], "y": origin[1], "z": origin[2],
            "dx": direction[0], "dy": direction[1], "dz": direction[2],
            "hit": claim.hit.is_some(),
        })],
    ) {
        decisions.resources.push((shooter.get(), event));
    }
}

#[cfg(test)]
mod tests {
    const PISTOL: u32 = 0x6370_1876;

    /// `SKEL_Head`'s tag in this game.
    const SKEL_HEAD: u32 = 0x34C5_3E77;

    #[test]
    fn the_server_names_the_part_from_the_tag_alone() {
        assert_eq!(super::part(SKEL_HEAD), "head");
        assert_eq!(super::part(romevi_natives::joaat("SKEL_L_Calf")), "leftLeg");
        // None, the root, and a tag that is no bone of this game's ped skeleton: no part.
        for unknown in [0, 0x6686_685C, 31086, u32::MAX] {
            assert_eq!(super::part(unknown), serde_json::Value::Null, "{unknown}");
        }
    }

    #[test]
    fn a_death_carries_the_killing_blow_s_bone_and_part() {
        let mut decisions = super::Decisions::default();
        let player = romevi_session::PlayerId::new(3);
        super::died(
            &mut decisions,
            player,
            crate::world::fights::Death {
                killer: Some(romevi_session::PlayerId::new(4)),
                weapon: PISTOL,
                bone: SKEL_HEAD,
            },
            Some(vec![player]),
        );
        let (to, died) = &decisions.resources[0];
        assert_eq!((*to, died.name.as_str()), (3, super::PLAYER_DIED));
        assert_eq!(died.args[0]["killer"], 4);
        assert_eq!(died.args[0]["bone"], SKEL_HEAD);
        assert_eq!(died.args[0]["part"], "head");
        assert!(matches!(
            &decisions.orders[0].1,
            romevi_session::Order::Damage(damage) if damage.bone == SKEL_HEAD
        ));
        // Nobody's death (a resource set the health to 0): no bone, no part.
        let mut decisions = super::Decisions::default();
        super::died(
            &mut decisions,
            player,
            crate::world::fights::Death {
                killer: None,
                weapon: 0,
                bone: 0,
            },
            None,
        );
        assert_eq!(decisions.resources[0].1.args[0]["bone"], 0);
        assert_eq!(
            decisions.resources[0].1.args[0]["part"],
            serde_json::Value::Null
        );
    }
}

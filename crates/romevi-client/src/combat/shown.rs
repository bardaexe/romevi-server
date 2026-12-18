// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How the server's damage order is shown in this game: as a hit the game plays itself
//! (`APPLY_DAMAGE_TO_PED` with the order's weapon, bone and attacker: its flinch, its reaction
//! by weapon and body part, its death), then the health set to exactly what the server ordered.
//!
//! The server stays the referee. The amount given to the game is measured against the health the
//! game shows, never more than leaves the ped alive unless the server ordered the death, and the
//! health is corrected right after the hit when the game's own sums differ (armour, a body part's
//! multiplier). For a while after a hit the local player's health is held at the server's
//! ([`Settle`]): damage the game applies a few frames later for that hit is undone.

use serde_json::{Value, json};

use crate::game::{Game, native};

/// The health a living ped keeps at least: an order that leaves a player alive never shows them
/// with less.
pub(super) const LOWEST_ALIVE: i64 = 1;

/// What `APPLY_DAMAGE_TO_PED` takes for a bone or a weapon the order does not name: the game's
/// own "none" (no body part; its default weapon). A weapon key of 0 would be read as a weapon.
pub(super) const NONE_ARGUMENT: i64 = -1;

/// Frames after a hit on the local player during which their health is held at the server's:
/// as long as the hooks let a queued damage of the order through (`hits::PASS_FRAMES`).
pub(super) const SETTLE_FRAMES: u32 = crate::combat::hits::PASS_FRAMES as u32;

/// One damage order as this game shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shown {
    /// The amount the game takes as a hit; none: no hit is shown, the health is only set (a
    /// resource set it, or the game shows too little health to take one).
    pub hit: Option<i64>,
    /// The health the ped has afterwards: the server's.
    pub health: i64,
}

/// How to show an order that leaves the ped at `ordered` health (`dead`: the server's death)
/// after taking `damage`, on a ped the game shows at `current` health (none: not known).
pub(super) fn plan(current: Option<i64>, ordered: f32, dead: bool, damage: f32) -> Shown {
    let health = if dead {
        0
    } else {
        (ordered.round() as i64).max(LOWEST_ALIVE)
    };
    let hit = match current {
        _ if damage <= 0.0 => None,
        None => None,
        // The death: all of what the game shows, so the game plays its own death.
        Some(current) if dead => Some(current.max(1)),
        // A hit that leaves the ped alive in the game's sums too.
        Some(current) => {
            let room = current - LOWEST_ALIVE;
            (room >= 1).then(|| (current - health).clamp(1, room))
        }
    };
    Shown { hit, health }
}

/// The order's bone as `APPLY_DAMAGE_TO_PED` takes it: the game's bone tag, or none.
pub(super) fn bone_argument(bone: u32) -> i64 {
    if bone == 0 {
        NONE_ARGUMENT
    } else {
        i64::from(bone)
    }
}

/// The order's weapon as `APPLY_DAMAGE_TO_PED` takes it: its key, or none.
pub(super) fn weapon_argument(weapon: u32) -> i64 {
    if weapon == 0 {
        NONE_ARGUMENT
    } else {
        i64::from(weapon)
    }
}

/// The local player's health held at the server's for a few frames after a hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Settle {
    pub health: i64,
    pub frames: u32,
}

impl Settle {
    /// After showing `shown`: held unless the server ordered the death.
    pub(super) fn after(shown: Shown, dead: bool) -> Option<Self> {
        (!dead).then_some(Self {
            health: shown.health,
            frames: SETTLE_FRAMES,
        })
    }

    /// One frame with the game showing `current`: the health to set (only when the game shows
    /// less than the server's; the game's own healing is left alone), and whether to go on. A
    /// player the game shows dead is left so: a death of their own world (a fall) is the game's.
    pub(super) fn step(&mut self, current: Option<i64>) -> (Option<i64>, bool) {
        if current.is_some_and(|current| current <= 0) {
            self.frames = 0;
            return (None, false);
        }
        self.frames = self.frames.saturating_sub(1);
        let set = current
            .filter(|current| *current < self.health)
            .map(|_| self.health);
        (set, self.frames > 0)
    }
}

/// Show `shown` on `ped`: the hit (with `bone`, `source` as the one who dealt it, and `weapon`),
/// then the server's health when the game shows another. The health the game showed after the
/// hit, for the log.
pub(super) fn show(
    game: &Game,
    ped: &Value,
    shown: Shown,
    (bone, weapon): (u32, u32),
    source: &Value,
) -> Option<i64> {
    if let Some(amount) = shown.hit {
        game.run(
            native!("APPLY_DAMAGE_TO_PED"),
            &[
                ped.clone(),
                json!(amount),
                json!(bone_argument(bone)),
                source.clone(),
                json!(false),
                json!(weapon_argument(weapon)),
            ],
        );
    }
    let after = health_of(game, ped);
    if after != Some(shown.health) {
        set_health(game, ped, shown.health, source);
    }
    after
}

/// The health the game shows for `ped`.
pub(super) fn health_of(game: &Game, ped: &Value) -> Option<i64> {
    game.int(native!("GET_ENTITY_HEALTH"), std::slice::from_ref(ped))
}

/// Set `ped`'s health (`killer`: who is blamed when it is 0).
pub(super) fn set_health(game: &Game, ped: &Value, health: i64, killer: &Value) {
    game.run(
        native!("SET_ENTITY_HEALTH"),
        &[
            ped.clone(),
            json!(health),
            killer.clone(),
            json!(false),
            json!(false),
        ],
    );
}

/// Whether the game shows `ped` dead or dying.
pub(super) fn dying(game: &Game, ped: &Value) -> bool {
    game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)])
}

/// A stand-in: invincible in this game, it is made hurtable for the length of the hit only,
/// so the game takes the hit and plays it.
pub(super) fn show_on_stand_in(
    game: &Game,
    ped: &Value,
    shown: Shown,
    hit: (u32, u32),
    source: &Value,
) -> Option<i64> {
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(false)],
    );
    let after = show(game, ped, shown, hit, source);
    if shown.health > 0 {
        game.run(
            native!("SET_ENTITY_INVINCIBLE"),
            &[ped.clone(), json!(true)],
        );
    }
    after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hit_takes_what_the_server_took_and_leaves_the_server_s_health() {
        assert_eq!(
            plan(Some(200), 150.0, false, 50.0),
            Shown {
                hit: Some(50),
                health: 150
            }
        );
        // The game shows less than the server had: the hit still shows, the health is the
        // server's after.
        assert_eq!(
            plan(Some(140), 150.0, false, 50.0),
            Shown {
                hit: Some(1),
                health: 150
            }
        );
    }

    #[test]
    fn a_hit_the_server_survives_never_kills_in_the_game() {
        // The server leaves 0.4: alive, so 1 in the game, and the hit leaves 1 at least.
        assert_eq!(
            plan(Some(30), 0.4, false, 29.6),
            Shown {
                hit: Some(29),
                health: LOWEST_ALIVE
            }
        );
        // At 1 there is no room for a hit: the health is only set.
        assert_eq!(plan(Some(1), 1.0, false, 10.0).hit, None);
    }

    #[test]
    fn the_server_s_death_takes_all_the_game_shows() {
        assert_eq!(
            plan(Some(80), 0.0, true, 80.0),
            Shown {
                hit: Some(80),
                health: 0
            }
        );
        // A ped the game already shows at 0 still gets its fatal hit.
        assert_eq!(plan(Some(0), 0.0, true, 5.0).hit, Some(1));
    }

    #[test]
    fn a_resource_s_health_or_an_unknown_one_is_only_set() {
        // Damage 0: a resource set the health (a heal too).
        assert_eq!(
            plan(Some(100), 180.0, false, 0.0),
            Shown {
                hit: None,
                health: 180
            }
        );
        assert_eq!(plan(None, 120.0, false, 30.0).hit, None);
    }

    #[test]
    fn no_bone_and_no_weapon_are_the_game_s_none() {
        assert_eq!(bone_argument(0), NONE_ARGUMENT);
        // `SKEL_Head`'s tag in this game.
        assert_eq!(bone_argument(0x34C5_3E77), 0x34C5_3E77);
        assert_eq!(weapon_argument(0), NONE_ARGUMENT);
        assert_eq!(weapon_argument(0xA271_9263), 0xA271_9263);
    }

    #[test]
    fn the_health_is_held_for_a_while_against_later_damage_only() {
        let shown = plan(Some(200), 150.0, false, 50.0);
        assert_eq!(Settle::after(shown, true), None, "a death is not held");
        let mut settle = Settle::after(shown, false).unwrap();
        // A queued damage of the hit lands a frame later: undone.
        assert_eq!(settle.step(Some(120)), (Some(150), true));
        // The game's own healing is left alone.
        assert_eq!(settle.step(Some(160)), (None, true));
        assert_eq!(settle.step(None), (None, true));
        for _ in 3..SETTLE_FRAMES {
            settle.step(Some(150));
        }
        assert_eq!(settle.step(Some(150)), (None, false), "held no longer");
        // A death of the player's own world meanwhile is not undone.
        let mut settle = Settle::after(shown, false).unwrap();
        assert_eq!(settle.step(Some(0)), (None, false));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server says of a copy besides its task and its weapon, carried out: its group,
//! outfit and the rest applied. Its weapon is `crate::game::arming`'s.

use romevi_session::entity::{PedDetail, ped_flag};
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::native;

/// Apply what the server decided of a copy (group, health's maximum, flags; the weapon is
/// [`crate::game::arming::arm`]'s).
pub(super) fn apply(
    game: &Game,
    ped: &Value,
    detail: &PedDetail,
    before: Option<&PedDetail>,
    simulating: bool,
) {
    if before.is_none_or(|b| b.max_health != detail.max_health) {
        game.run(
            native!("SET_PED_MAX_HEALTH"),
            &[ped.clone(), json!(detail.max_health)],
        );
    }
    if detail.group != 0 && before.is_none_or(|b| b.group != detail.group) {
        // A group the game does not have yet takes nobody: it is added first (it adds or
        // finds, so a group already there is kept).
        game.run(native!("ADD_RELATIONSHIP_GROUP"), &[json!(detail.group)]);
        game.run(
            native!("SET_PED_RELATIONSHIP_GROUP_HASH"),
            &[ped.clone(), json!(detail.group)],
        );
    }
    let frozen = detail.flags & ped_flag::FROZEN != 0;
    if before.is_none_or(|b| (b.flags & ped_flag::FROZEN != 0) != frozen) {
        game.run(
            native!("FREEZE_ENTITY_POSITION"),
            &[ped.clone(), json!(frozen)],
        );
    }
    // A copy this game does not simulate is never hurt here; a simulated one as the server
    // says (its hits are claims all the same).
    let invincible = !simulating || detail.flags & ped_flag::INVINCIBLE != 0;
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(invincible)],
    );
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players in a copy of a shared vehicle: their stand-ins seated in it.

use std::collections::BTreeMap;

use romevi_session::PlayerId;
use romevi_session::entity;
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::world::registry;

/// The other players in it: their stand-ins seated in the copy (`seated`: where they sat last
/// frame), and listed in `riders`.
pub(super) fn seat_riders(
    game: &Game,
    seated: &BTreeMap<PlayerId, (u128, i8)>,
    me: Option<PlayerId>,
    shared: &entity::Shared,
    guid: u128,
    vehicle: &Value,
    riders: &mut BTreeMap<PlayerId, (u128, i8)>,
) {
    for (seat, player) in &shared.seats {
        if Some(*player) == me {
            continue;
        }
        let Some(stand_in) = registry::stand_in(*player) else {
            continue;
        };
        if seated.get(player) != Some(&(guid, *seat)) {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[handle(stand_in), vehicle.clone(), json!(seat)],
            );
        }
        riders.insert(*player, (guid, *seat));
    }
}

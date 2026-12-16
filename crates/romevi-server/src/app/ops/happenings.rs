// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the registry did, told: each feature names its own events (vehicles, peds, pickups,
//! streets), so the translation sits above them all.
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use serde_json::json;

use crate::world::decisions::Decisions;
use crate::world::entities::Happening;
use crate::world::vehicles::{DESTROYED, LEFT, REMOVED, SIMULATOR, event};

/// What the registry did, told: resources hear every one.
pub(crate) fn told(happenings: Vec<Happening>, decisions: &mut Decisions) {
    for happening in happenings {
        let told = match happening {
            Happening::Simulator {
                entity,
                from,
                to,
                generation,
            } => event(
                SIMULATOR,
                json!({
                    "entity": entity.get(),
                    "simulator": to.map(PlayerId::get),
                    "previous": from.map(PlayerId::get),
                    "generation": generation,
                }),
            )
            .map(|event| (to.map_or(0, PlayerId::get), event)),
            Happening::Left {
                player,
                entity,
                seat,
            } => match EntityId::new(player.get()) {
                Some(ped) => crate::world::peds::left_vehicle(ped, entity, seat),
                None => event(LEFT, json!({"vehicle": entity.get(), "seat": seat}))
                    .map(|event| (player.get(), event)),
            },
            Happening::Removed { entity, reason } => event(
                REMOVED,
                json!({"entity": entity.get(), "reason": reason.name()}),
            )
            .map(|event| (0, event)),
            Happening::Destroyed { entity } => {
                event(DESTROYED, json!({"vehicle": entity.get()})).map(|event| (0, event))
            }
            Happening::Died {
                entity,
                killer,
                weapon,
                // A death in the ped's own game: no blow the server took, so no bone.
            } => crate::world::peds::died_event(entity, killer, weapon, 0),
            Happening::Respawned { entity } => crate::world::objects::respawned(entity),
            // The game's own business: only it is told.
            Happening::Populate {
                player,
                cells,
                limits,
            } => {
                if let Some(event) = crate::world::streets::populate_event(&cells, limits) {
                    decisions.order([player], &event);
                }
                None
            }
        };
        decisions.resources.extend(told);
    }
}

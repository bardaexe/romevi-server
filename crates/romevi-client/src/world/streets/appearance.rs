// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How this game's own look, proposed with them, and the copies of the streets' own given the
//! look their game proposed.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId, Kind};
use romevi_session::packet::{Appearance, MAX_APPEARANCES, ToServer};
use serde_json::{Value, json};

use crate::game::{Game, native};
use crate::world::registry;

use super::state::{Dressing, handle_value};

/// An appearance not answered is asked for again after this.
pub(super) const ASK_AGAIN: Duration = Duration::from_secs(5);

/// How this game's own `entity` (of `kind`) looks: a pedestrian's outfit
/// (`_GET_EQUIPPED_OUTFIT_FOR_PED`), a car's dirt (`GET_VEHICLE_DIRT_LEVEL`). What cannot be
/// read is left out.
pub(super) fn appearance(game: &Game, kind: Kind, entity: &Value) -> Appearance {
    let one = std::slice::from_ref(entity);
    match kind {
        // The outfit is a hash: its 32 bits, however the native's int came back.
        Kind::Ped => Appearance {
            outfit: game
                .int(native!("_GET_EQUIPPED_OUTFIT_FOR_PED"), one)
                .map_or(0, |outfit| outfit as u32),
            dirt: None,
        },
        Kind::Vehicle => Appearance {
            outfit: 0,
            dirt: game.float(native!("GET_VEHICLE_DIRT_LEVEL"), one),
        },
        Kind::Object => Appearance::default(),
    }
    .checked()
}

/// Once a frame: each copy of the streets' own is given the appearance the server has for it,
/// once per copy; what is not known yet is asked about (the request to send, if any). What
/// the views no longer list is forgotten.
pub(super) fn dress(
    game: &Game,
    dressing: &mut Dressing,
    listed: &BTreeMap<EntityId, &entity::Shared>,
    now: Instant,
) -> Option<ToServer> {
    // The streets' own, and those of a running street event, which its host proposes alike.
    let street = |id: &EntityId| {
        listed
            .get(id)
            .is_some_and(|shared| shared.street || shared.event)
    };
    dressing.known.retain(|id, _| street(id));
    dressing.asked.retain(|id, _| street(id));
    dressing.dressed.retain(|id, _| street(id));
    let copies = registry::vehicles()
        .into_iter()
        .map(|(id, guid, _)| (id, guid, Kind::Vehicle))
        .chain(
            registry::peds()
                .into_iter()
                .map(|(id, guid, _)| (id, guid, Kind::Ped)),
        );
    let mut ask = Vec::new();
    for (id, guid, kind) in copies.filter(|(id, _, _)| street(id)) {
        if dressing.dressed.get(&id) == Some(&guid) {
            continue;
        }
        if let Some(appearance) = dressing.known.get(&id).copied() {
            put_on(game, dressing, kind, guid, appearance);
            dressing.dressed.insert(id, guid);
        } else if ask.len() < MAX_APPEARANCES
            && dressing
                .asked
                .get(&id)
                .is_none_or(|since| now.saturating_duration_since(*since) >= ASK_AGAIN)
        {
            dressing.asked.insert(id, now);
            ask.push(id.get());
        }
    }
    (!ask.is_empty()).then_some(ToServer::Appearance { entities: ask })
}

/// Shared entity `id` is this game's own `guid`, which looks as it does: it is never dressed.
pub(crate) fn looks_as_it_does(id: EntityId, guid: u128) {
    if let Ok(mut streets) = super::state::STATE.lock() {
        streets.dressing.dressed.insert(id, guid);
    }
}

/// Give copy `guid` (of `kind`) `appearance`.
pub(super) fn put_on(
    game: &Game,
    dressing: &mut Dressing,
    kind: Kind,
    guid: u128,
    appearance: Appearance,
) {
    let entity = handle_value(guid);
    match kind {
        Kind::Ped if appearance.outfit != 0 => {
            // The game takes only an outfit it knows, and says so.
            let worn = game.bool(
                native!("_SET_PRESET_OUTFIT_FOR_PED"),
                &[entity, json!(appearance.outfit as i32)],
            );
            let (before_worn, before_refused) = (dressing.worn, dressing.refused);
            if worn {
                dressing.worn += 1;
            } else {
                dressing.refused += 1;
            }
            // Logged as the counts double: enough to tell in the game whether outfits carry.
            let doubled = |before: u32, after: u32| after != before && after.is_power_of_two();
            if doubled(before_worn, dressing.worn) || doubled(before_refused, dressing.refused) {
                tracing::info!(
                    "streets: {} outfits put on copies of the streets' pedestrians, {} the game refused",
                    dressing.worn,
                    dressing.refused
                );
            }
        }
        Kind::Vehicle => {
            if let Some(dirt) = appearance.dirt {
                game.run(native!("SET_VEHICLE_DIRT_LEVEL"), &[entity, json!(dirt)]);
            }
        }
        _ => {}
    }
}

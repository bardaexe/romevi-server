// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's answers carried out, street drivers given their drive, and the player dealing
//! with the streets' own recorded.

use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::entity::{self, EntityId, Kind};
use romevi_session::{DRIVER, PlayerId};
use serde_json::json;

use crate::game::local::Reading;
use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::telemetry::{self, Entity, Record, act, decision};
use crate::world::registry;

use super::deletions::{delete, deletes};
use super::state::{Proposed, Streets, guid};
use super::tick::LISTED_WITHIN;

/// A proposal never answered is let be after this many times [`LISTED_WITHIN`].
const UNANSWERED_FOR: u32 = 5;

/// `TASK_VEHICLE_DRIVE_WANDER`'s speed (metres a second) and driving style (the game's
/// ordinary careful driving, 786603).
pub(super) const WANDER_SPEED: f32 = 12.0;

pub(super) const WANDER_STYLE: u32 = 786_603;

/// What the server answered.
pub(super) fn answered(
    game: &Game,
    streets: &mut Streets,
    accepted: &[(u32, EntityId)],
    refused: &[(u32, u32)],
    now: Instant,
) {
    if !accepted.is_empty() {
        telemetry::record(Record::Decision {
            decision: decision::STREET_ACCEPTED,
            entity: Entity::None,
            weapon: 0,
            value: accepted.len() as f32,
            code: 0,
        });
    }
    for (reference, id) in accepted {
        if let Some(own) = streets.proposed.remove(reference) {
            streets.accepted.push((*id, Proposed { since: now, ..own }));
        }
    }
    for (reference, code) in refused {
        telemetry::record(Record::Decision {
            decision: decision::STREET_REFUSED,
            entity: Entity::None,
            weapon: 0,
            value: 1.0,
            code: *code,
        });
        let Some(own) = streets.proposed.remove(reference) else {
            continue;
        };
        // A double, another game's cell, the street full, or a resource's refusal: the shared
        // ones stand for it, or the server's owner does not want it. Otherwise it stays this
        // game's own.
        if deletes(*code) {
            delete(game, streets, own.handle, own.guid, now);
        } else {
            streets.own.insert(own.handle, now);
        }
    }
    // Proposals never answered are let be.
    streets
        .proposed
        .retain(|_, own| now.saturating_duration_since(own.since) < LISTED_WITHIN * UNANSWERED_FOR);
}

/// The street drivers this game simulates drive about: told once a generation.
pub(super) fn drive(
    game: &Game,
    streets: &mut Streets,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
) {
    let Some(me) = me else {
        return;
    };
    let mut driving = BTreeMap::new();
    for car in entities
        .iter()
        .filter(|e| e.street && e.kind == Kind::Vehicle && e.simulator == Some(me))
    {
        let Some(driver) = car
            .seats
            .iter()
            .find(|(seat, _)| *seat == DRIVER)
            .and_then(|(_, holder)| EntityId::new(holder.get()))
        else {
            continue;
        };
        if streets.driving.get(&driver) != Some(&car.generation)
            && let (Some(ped), Some(vehicle)) = (registry::ped(driver), registry::vehicle(car.id))
        {
            game.run(
                native!("TASK_VEHICLE_DRIVE_WANDER"),
                &[
                    handle(ped),
                    handle(vehicle),
                    json!(WANDER_SPEED),
                    json!(WANDER_STYLE),
                    json!(false),
                ],
            );
        }
        driving.insert(driver, car.generation);
    }
    streets.driving = driving;
}

/// The player dealing with the streets' own: in a street car (`arg` 1), or having hurt a
/// street pedestrian (`arg` 2). Once each.
pub(super) fn dealt(
    game: &Game,
    streets: &mut Streets,
    reading: &Reading,
    listed: &BTreeMap<EntityId, &entity::Shared>,
) {
    let dealt = &mut streets.dealt;
    // Forget what is no longer near.
    dealt.retain(|(id, _)| listed.contains_key(id));
    let mut deal = |id: EntityId, kind: Kind, arg: i32| {
        if dealt.insert((id, arg)) {
            telemetry::record(Record::Action {
                action: act::STREET,
                weapon: reading.weapon,
                entity: match kind {
                    Kind::Vehicle => Entity::Vehicle(id.get()),
                    _ => Entity::Ped(id.get()),
                },
                arg,
            });
        }
    };
    if let Some(car) = reading
        .vehicle
        .as_ref()
        .and_then(guid)
        .and_then(registry::vehicle_of)
        .filter(|id| listed.get(id).is_some_and(|shared| shared.street))
    {
        deal(car, Kind::Vehicle, 1);
    }
    for (id, ped, _) in registry::peds() {
        if listed.get(&id).is_some_and(|shared| shared.street)
            && game.bool(
                native!("HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY"),
                &[handle(ped), reading.ped.clone(), json!(true), json!(false)],
            )
        {
            deal(id, Kind::Ped, 2);
        }
    }
}

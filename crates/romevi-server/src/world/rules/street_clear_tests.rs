// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places kept clear of the streets' pedestrians: the resources' calls, the proposals
//! refused in them, the games told them, and the pedestrians taken out of them.
use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind, status};
use romevi_session::order::{ClearZone, MAX_CLEAR_ZONES};
use romevi_session::packet::Ambient;
use romevi_session::{DRIVER, PlayerId};

use super::street_clear::ClearRefusal;
use super::tests::{moment, world};
use crate::world::World;
use crate::world::entities::limits::{Lifetimes, Limits};
use crate::world::entities::{Happening, Origin, Orphan, Presence, Refusal};
use crate::world::streets::Asked;

/// Streets shared with room for everything the tests propose.
const SHARED: Limits = Limits {
    cell_peds: 8,
    cell_vehicles: 8,
    cell_parked: 8,
    player_peds: 8,
    player_vehicles: 8,
    player_parked: 8,
    closed: false,
};

/// A model no game would make, for the proposals.
const PED_MODEL: u64 = 0xBEEF;
/// A car's model no game would make.
const CAR_MODEL: u64 = 0xC0FFEE;

/// A round place of `radius` round the map's centre, between `floor` and `ceiling`.
fn circle(radius: f32, floor: Option<f32>, ceiling: Option<f32>) -> ClearZone {
    ClearZone::Round {
        center: [0.0; 3],
        radius,
        floor,
        ceiling,
    }
}

/// A round place 20 m wide round the map's centre.
fn square() -> ClearZone {
    circle(20.0, None, None)
}

/// Player `id` in the world at `x` metres east of the map's centre.
fn at(id: u64, x: f32) -> Presence {
    Presence {
        id: PlayerId::new(id),
        position: Some([x, 0.0, 0.0]),
        active: true,
    }
}

/// A proposal of kind `kind` at `x` metres east of the map's centre.
fn proposal(reference: u32, kind: Kind, x: f32) -> Ambient {
    let (model, engine) = match kind {
        Kind::Vehicle => (CAR_MODEL, 1000.0),
        _ => (PED_MODEL, 200.0),
    };
    Ambient {
        reference,
        kind: kind.code(),
        model,
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    }
}

/// The places each game was told in `happenings`, by player.
fn told(happenings: &[Happening]) -> Vec<(u64, Vec<ClearZone>)> {
    happenings
        .iter()
        .filter_map(|happening| match happening {
            Happening::Populate { player, clear, .. } => Some((player.get(), clear.clone())),
            _ => None,
        })
        .collect()
}

/// One round of the registry's upkeep with the streets `limits`, as if it were due.
fn round<L>(
    world: &mut World<L>,
    players: &[Presence],
    limits: Limits,
    now: Instant,
) -> Vec<Happening> {
    world.entities.hurry();
    let lifetimes = Lifetimes {
        streets: limits,
        ..Lifetimes::default()
    };
    world.entities.maintain(now, players, lifetimes)
}

#[test]
fn a_resource_adds_replaces_and_removes_its_places_and_the_server_keeps_at_most_the_most() {
    let now = Instant::now();
    let mut world = world(&[], now);
    assert_eq!(
        world.set_street_clear("market", "square", Some(square())),
        Ok(false)
    );
    assert_eq!(
        world.set_street_clear("market", "square", Some(square())),
        Ok(true)
    );
    assert_eq!(
        world.set_street_clear("other", "square", Some(square())),
        Ok(false)
    );
    assert_eq!(
        world.street_clear_zones("market"),
        [("square".into(), square())]
    );
    let upside_down = circle(20.0, Some(5.0), Some(1.0));
    let refused = world.set_street_clear("market", "bad", Some(upside_down));
    assert_eq!(refused, Err(ClearRefusal::Shape));
    assert_eq!(world.set_street_clear("market", "square", None), Ok(true));
    assert_eq!(world.set_street_clear("market", "square", None), Ok(false));
    assert!(world.street_clear_zones("market").is_empty());
    for index in 1..MAX_CLEAR_ZONES {
        let name = format!("zone {index}");
        assert_eq!(
            world.set_street_clear("market", &name, Some(square())),
            Ok(false)
        );
    }
    let full = world.set_street_clear("market", "one more", Some(square()));
    assert_eq!(full, Err(ClearRefusal::Full));
    // A name it has may still be given a new place.
    assert_eq!(
        world.set_street_clear("other", "square", Some(square())),
        Ok(true)
    );
    world.street_clear_stopped("market");
    assert_eq!(world.street_clear.len(), 1, "the other resource's stays");
}

#[test]
fn a_pedestrian_on_foot_proposed_in_a_place_is_refused_and_cars_and_their_people_are_not() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    round(&mut world, &[at(1, 0.0)], SHARED, now);
    world
        .set_street_clear("market", "square", Some(square()))
        .unwrap();
    let mut seated = proposal(3, Kind::Ped, 2.0);
    seated.seat = Some((2, DRIVER));
    let asked = Asked {
        player: PlayerId::new(1),
        connection: 101,
        proposals: vec![
            proposal(1, Kind::Ped, 1.0),
            proposal(2, Kind::Vehicle, 2.0),
            seated,
            proposal(4, Kind::Ped, 40.0),
        ],
    };
    let asked_about: Vec<u32> = world
        .street_events(&asked)
        .iter()
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(
        asked_about,
        [2, 3, 4],
        "the resources are not asked about one refused already"
    );
    let settings = (SHARED, Default::default());
    let decisions = world.settle_street(asked, &BTreeSet::new(), settings, moment(now));
    let romevi_session::Order::StreetAnswer(answer) = &decisions.orders[0].1 else {
        panic!("the streets' answer");
    };
    assert_eq!(answer.refused, [(1, Refusal::Resource as u32)]);
    let accepted: Vec<u32> = answer
        .accepted
        .iter()
        .map(|(reference, _)| *reference)
        .collect();
    assert_eq!(accepted, [2, 3, 4]);
}

#[test]
fn every_game_in_the_world_is_told_each_change_and_a_joiner_is_told_at_once() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let off = Limits::default();
    let waiting = Presence {
        active: false,
        ..at(2, 0.0)
    };
    // No place and the streets not shared: nothing is sent, as before.
    assert!(told(&round(&mut world, &[at(1, 0.0), waiting], off, now)).is_empty());
    world
        .set_street_clear("market", "square", Some(square()))
        .unwrap();
    let happened = round(&mut world, &[at(1, 0.0), waiting], off, now);
    assert_eq!(
        told(&happened),
        [(1, vec![square()])],
        "not the one still joining"
    );
    assert!(told(&round(&mut world, &[at(1, 0.0), waiting], off, now)).is_empty());
    // It joins: told at once.
    let both = [at(1, 0.0), at(2, 0.0)];
    assert_eq!(
        told(&round(&mut world, &both, off, now)),
        [(2, vec![square()])]
    );
    // Replaced, removed, and the resource stopped: each time every game again.
    let wider = circle(30.0, None, None);
    world
        .set_street_clear("market", "square", Some(wider))
        .unwrap();
    let everyone = |clear: Vec<ClearZone>| vec![(1, clear.clone()), (2, clear)];
    assert_eq!(
        told(&round(&mut world, &both, off, now)),
        everyone(vec![wider])
    );
    world.set_street_clear("market", "square", None).unwrap();
    assert_eq!(
        told(&round(&mut world, &both, off, now)),
        everyone(Vec::new())
    );
    world
        .set_street_clear("market", "gate", Some(square()))
        .unwrap();
    round(&mut world, &both, off, now);
    world.resource_stopped("market");
    assert_eq!(
        told(&round(&mut world, &both, off, now)),
        everyone(Vec::new())
    );
    assert!(told(&round(&mut world, &both, off, now)).is_empty());
}

/// A body at `x` metres east of the map's centre.
fn body(x: f32) -> Body {
    Body {
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 1000.0,
        body: 1000.0,
        flags: 0,
        doors: 0,
        inputs: Default::default(),
    }
}

#[test]
fn only_the_streets_own_pedestrians_on_foot_and_alive_leave_a_place() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let player = PlayerId::new(1);
    let entities = &mut world.entities;
    let mut make = |kind: Kind, origin: Origin, x: f32| -> EntityId {
        let model = if kind == Kind::Vehicle {
            CAR_MODEL
        } else {
            PED_MODEL
        };
        entities.create(kind, model, &body(x), origin).unwrap()
    };
    let walker = make(Kind::Ped, Origin::Street(player), 1.0);
    let outside = make(Kind::Ped, Origin::Street(player), 60.0);
    let driver = make(Kind::Ped, Origin::Street(player), 2.0);
    let car = make(Kind::Vehicle, Origin::Street(player), 2.0);
    let dead = make(Kind::Ped, Origin::Street(player), 3.0);
    let kept = make(Kind::Ped, Origin::Street(player), 4.0);
    let made = make(Kind::Ped, Origin::Resource("market".into()), 5.0);
    let brought = make(Kind::Ped, Origin::Player(player), 6.0);
    let event = make(
        Kind::Ped,
        Origin::Event {
            event: 1,
            host: player,
        },
        7.0,
    );
    world.entities.sit_ped(driver, car, DRIVER, now).unwrap();
    if let Some(entity) = world.entities.get_mut(dead) {
        entity.body.flags |= status::DESTROYED;
    }
    if let Some(entity) = world.entities.get_mut(kept) {
        entity.orphan = Orphan::Keep;
        entity.orphan_chosen = true;
    }
    // No place yet: all stay.
    round(&mut world, &[at(1, 0.0)], SHARED, now);
    assert!(world.entities.get(walker).is_some());
    world
        .set_street_clear("market", "square", Some(square()))
        .unwrap();
    round(&mut world, &[at(1, 0.0)], SHARED, now);
    assert!(
        world.entities.get(walker).is_none(),
        "the streets' own on foot leaves"
    );
    for stays in [outside, driver, car, dead, kept, made, brought, event] {
        assert!(world.entities.get(stays).is_some(), "{stays:?} stays");
    }
}

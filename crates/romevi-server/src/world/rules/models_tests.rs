// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which models games may bring into the shared world.
use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::entity::{Body, Kind};
use romevi_session::order::StreetAnswer;
use romevi_session::packet::Ambient;
use romevi_session::{DRIVER, Motion, Order, Player, PlayerId, Transform};

use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::entities::known_models::ModelRules;
use crate::world::entities::limits::Limits;
use crate::world::roster::Seat;
use crate::world::streets::Asked;
use crate::world::vehicles::Pending;
use crate::world::{Moment, World};

const COMMON: u64 = 0xC0FFEE;
const RARE: u64 = 0xBEEF;
const STRICT: ModelRules = ModelRules {
    check: Check::Refuse,
    players: 3,
};

/// Three players of three accounts, each in the world.
fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for id in 1..=3 {
        let motion = Motion {
            sequence: 1,
            transform: Some(Transform::new([0.0; 3], 0.0).unwrap()),
        };
        world.players.insert(
            PlayerId::new(id),
            Player {
                id: PlayerId::new(id),
                name: format!("player {id}"),
                motion: Some(motion),
            },
        );
        let mut seat = Seat::new((), id, now);
        seat.loaded = Some(world.world_epoch);
        seat.account = Some(format!("account:{id}"));
        world.seats.insert(PlayerId::new(id), seat);
    }
    world
}

fn moment(now: Instant) -> Moment {
    Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    }
}

/// `player`'s game proposes a parked car of `model` for the streets: the answer's code for it, 0
/// when no rule of models refused it.
fn propose(world: &mut World<()>, player: u64, model: u64, rules: ModelRules) -> (u32, Decisions) {
    let car = Ambient {
        reference: 1,
        kind: Kind::Vehicle.code(),
        model,
        position: [5.0, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 1000.0,
        body: 1000.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    };
    let asked = Asked {
        player: PlayerId::new(player),
        connection: player,
        proposals: vec![car],
    };
    let limits = Limits {
        cell_peds: 8,
        cell_vehicles: 8,
        cell_parked: 8,
        player_peds: 8,
        player_vehicles: 8,
        player_parked: 8,
        closed: false,
    };
    let now = moment(Instant::now());
    let decided = world.settle_street(asked, &BTreeSet::new(), (limits, rules), now);
    let refused = decided.orders.iter().find_map(|(_, order)| match order {
        Order::StreetAnswer(StreetAnswer { refused, .. }) => refused.first().copied(),
        _ => None,
    });
    (refused.map_or(0, |(_, code)| code), decided)
}

const UNKNOWN: u32 = Refusal::Model as u32;

#[test]
fn a_model_becomes_known_from_the_third_account_whose_streets_have_it() {
    let now = Instant::now();
    let mut world = world(now);
    // Until three accounts played here nothing is unknown.
    for player in 1..=2 {
        let (code, decided) = propose(&mut world, player, COMMON, STRICT);
        assert_ne!(code, UNKNOWN);
        assert_eq!(decided.models, [(COMMON, format!("account:{player}"))]);
    }
    let (code, decided) = propose(&mut world, 3, RARE, STRICT);
    assert_eq!(code, UNKNOWN);
    assert_eq!(decided.findings.len(), 1);
    assert_eq!(decided.models.len(), 1, "counted all the same");
    let (code, _) = propose(&mut world, 3, COMMON, STRICT);
    assert_ne!(code, UNKNOWN, "the third to have it");
    let (code, decided) = propose(&mut world, 1, COMMON, STRICT);
    assert_ne!(code, UNKNOWN);
    assert!(decided.models.is_empty(), "nothing new to keep");
    // The owner only logs it, or turned it off.
    let log = ModelRules {
        check: Check::Log,
        ..STRICT
    };
    assert_ne!(propose(&mut world, 1, RARE, log).0, UNKNOWN);
    let off = ModelRules {
        players: 0,
        ..STRICT
    };
    assert_ne!(propose(&mut world, 1, 0xF00D, off).0, UNKNOWN);
}

#[test]
fn a_vehicle_brought_in_is_of_a_known_model_or_one_a_resource_allows() {
    let now = Instant::now();
    let mut world = world(now);
    for player in 1..=3 {
        propose(&mut world, player, COMMON, STRICT);
    }
    let bring = |world: &mut World<()>, model| {
        let pending = Pending::Propose {
            player: PlayerId::new(1),
            connection: 1,
            reference: 1,
            model,
            body: Body::at([1.0, 0.0, 0.0], 0.0),
            seat: DRIVER,
        };
        let decided = world.settle(pending, false, moment(now), STRICT);
        world.entities.leave(PlayerId::new(1));
        decided.orders.iter().find_map(|(_, order)| match order {
            Order::Proposal(answer) => Some(answer.code),
            _ => None,
        })
    };
    assert_eq!(bring(&mut world, COMMON), Some(0));
    assert_eq!(bring(&mut world, RARE), Some(UNKNOWN));
    world.set_proposal_allowed("cars", Some((RARE, true)));
    assert_eq!(bring(&mut world, RARE), Some(0));
    world.set_proposal_allowed("cars", Some((COMMON, false)));
    assert_eq!(bring(&mut world, COMMON), Some(Refusal::Resource as u32));
    // The resource stopped: its words go.
    world.set_proposal_allowed("cars", None);
    assert_eq!(bring(&mut world, COMMON), Some(0));
    assert_eq!(bring(&mut world, RARE), Some(UNKNOWN));
}

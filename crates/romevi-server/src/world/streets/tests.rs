// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::entity::{Body, Detail, EntityId, Kind};
use romevi_session::packet::Ambient;
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

use crate::world::entities::{Happening, Origin, Presence, Refusal, Registry};

use crate::world::entities::cells::GRACE;
use crate::world::entities::{Lifetimes, Removal};

pub(super) const LIMITS: Limits = Limits {
    cell_peds: 4,
    cell_vehicles: 2,
    cell_parked: 2,
    player_peds: 6,
    player_vehicles: 3,
    player_parked: 3,
    closed: false,
};

pub(super) fn at(id: u64, x: f32, y: f32) -> Presence {
    Presence {
        id: PlayerId::new(id),
        position: Some([x, y, 0.0]),
        active: true,
    }
}

pub(super) fn ped(reference: u32, x: f32, y: f32) -> Ambient {
    Ambient {
        reference,
        kind: Kind::Ped.code(),
        model: 0xBEEF,
        position: [x, y, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    }
}

pub(super) fn car(reference: u32, x: f32, y: f32) -> Ambient {
    Ambient {
        kind: Kind::Vehicle.code(),
        model: 0xC0FFEE,
        engine: 1000.0,
        body: 1000.0,
        ..ped(reference, x, y)
    }
}

pub(super) fn lifetimes() -> Lifetimes {
    Lifetimes {
        streets: LIMITS,
        ..Lifetimes::default()
    }
}

/// `settle` at the time it is called.
pub(super) fn settle(
    registry: &mut Registry,
    player: PlayerId,
    at: Option<[f32; 3]>,
    proposals: &[Ambient],
    limits: Limits,
) -> Vec<Answer> {
    super::settle(registry, player, at, proposals, limits, Instant::now())
}

fn told(happenings: &[Happening]) -> BTreeMap<u64, Vec<(i32, i32)>> {
    happenings
        .iter()
        .filter_map(|h| match h {
            Happening::Populate { player, cells, .. } => Some((player.get(), cells.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn each_cell_has_one_populator_kept_while_near() {
    let mut registry = Registry::default();
    let start = Instant::now();
    // Two players 100 m apart: the cells between them are given once, each to the nearer.
    let players = [at(1, 10.0, 10.0), at(2, 110.0, 10.0)];
    let happened = registry.maintain(start, &players, lifetimes());
    let cells = told(&happened);
    assert_eq!(cells.len(), 2, "both games are told");
    let (one, two) = (&cells[&1], &cells[&2]);
    assert!(
        one.iter().all(|c| !two.contains(c)),
        "no cell is given twice"
    );
    assert_eq!(
        registry.streets.populator(0, (0, 0)),
        Some(PlayerId::new(1))
    );
    assert_eq!(
        registry.streets.populator(0, (-1, 0)),
        Some(PlayerId::new(1))
    );
    assert_eq!(
        registry.streets.populator(0, (1, 0)),
        Some(PlayerId::new(2))
    );
    // Nothing changed: nobody is told again.
    let later = start + entities::MAINTAIN_EVERY;
    assert!(told(&registry.maintain(later, &players, lifetimes())).is_empty());
    // Player 2 walks into cell (0, 0): player 1, still near it, keeps it.
    let players = [at(1, 10.0, 10.0), at(2, 60.0, 10.0)];
    registry.maintain(later + entities::MAINTAIN_EVERY, &players, lifetimes());
    assert_eq!(
        registry.streets.populator(0, (0, 0)),
        Some(PlayerId::new(1))
    );
    // Player 1 leaves the world: player 2 takes every cell near them, and both are told.
    let players = [
        Presence {
            active: false,
            ..at(1, 10.0, 10.0)
        },
        at(2, 60.0, 10.0),
    ];
    let happened = registry.maintain(later + 2 * entities::MAINTAIN_EVERY, &players, lifetimes());
    let cells = told(&happened);
    assert_eq!(cells[&1], [], "player 1 populates nothing now");
    assert!(cells[&2].contains(&(0, 0)));
    assert_eq!(
        registry.streets.populator(0, (0, 0)),
        Some(PlayerId::new(2))
    );
    // The streets off: nobody populates.
    let happened = registry.maintain(
        later + 3 * entities::MAINTAIN_EVERY,
        &players,
        Lifetimes::default(),
    );
    assert_eq!(told(&happened)[&2], []);
    assert_eq!(registry.streets.populator(0, (0, 0)), None);
}

#[test]
fn proposals_are_held_to_cells_limits_and_doubles() {
    let mut registry = Registry::default();
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    let players = [at(1, 10.0, 10.0), at(2, 300.0, 10.0)];
    registry.maintain(Instant::now(), &players, lifetimes());
    let here = Some([10.0, 10.0, 0.0]);
    let answers = settle(
        &mut registry,
        one,
        here,
        &[
            ped(1, 20.0, 20.0),
            ped(2, 20.5, 20.0), // the same ped again
            ped(3, 30.0, 20.0),
            ped(4, 150.0, 20.0), // player 2's cell
            ped(5, 10.0, 200.0), // beyond reach
            Ambient {
                model: 0,
                ..ped(6, 40.0, 20.0)
            },
            ped(7, 50.0, 20.0),
            ped(8, 60.0, 20.0),
            ped(9, 70.0, 20.0), // the cell's fifth
        ],
        LIMITS,
    );
    let refused: Vec<(u32, Refusal)> = answers
        .iter()
        .filter_map(|a| match a {
            Answer::Refused(reference, code) => Some((*reference, *code)),
            Answer::Accepted(..) => None,
        })
        .collect();
    assert_eq!(
        refused,
        [
            (2, Refusal::Duplicate),
            (4, Refusal::NotYours),
            (5, Refusal::TooFar),
            (6, Refusal::State),
            (9, Refusal::Limit),
        ]
    );
    let accepted: Vec<EntityId> = answers
        .iter()
        .filter_map(|a| match a {
            Answer::Accepted(_, id) => Some(*id),
            Answer::Refused(..) => None,
        })
        .collect();
    assert_eq!(accepted.len(), 4);
    for id in &accepted {
        let entity = registry.get(*id).unwrap();
        assert!(entity.ambient());
        assert_eq!(entity.simulator, Some(one), "the proposer simulates it");
    }
    assert_eq!(registry.simulated_by(one).len(), 4);
    // Out of the world, nothing is taken.
    assert_eq!(
        settle(&mut registry, two, None, &[ped(1, 300.0, 20.0)], LIMITS),
        [Answer::Refused(1, Refusal::Absent)]
    );
    // A game's own limit: player 1 simulates 4 peds; cell (-1, 0) takes 2 more, then no more.
    let answers = settle(
        &mut registry,
        one,
        here,
        &[
            ped(1, -20.0, 20.0),
            ped(2, -30.0, 20.0),
            ped(3, -40.0, 20.0),
        ],
        LIMITS,
    );
    assert_eq!(answers[2], Answer::Refused(3, Refusal::Limit));
}

#[test]
fn traffic_comes_with_its_driver_and_a_player_takes_it() {
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    let start = Instant::now();
    registry.maintain(start, &[at(1, 10.0, 10.0)], lifetimes());
    let driver = Ambient {
        seat: Some((1, DRIVER)),
        ..ped(2, 20.0, 20.0)
    };
    // The ped comes first in the proposal; the car is settled first all the same.
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[driver, car(1, 20.0, 20.0)],
        LIMITS,
    );
    let [Answer::Accepted(1, vehicle), Answer::Accepted(2, walker)] = answers[..] else {
        panic!("{answers:?}");
    };
    assert_eq!(
        registry.seat_of(entities::holder(walker)),
        Some((vehicle, DRIVER))
    );
    // A driver naming a car that was not accepted is refused.
    let lone = Ambient {
        seat: Some((9, DRIVER)),
        ..ped(3, 60.0, 20.0)
    };
    assert_eq!(
        settle(&mut registry, one, Some([10.0, 10.0, 0.0]), &[lone], LIMITS),
        [Answer::Refused(3, Refusal::Seat)]
    );
    // A player takes the wheel: the driver is out, and the car is the player's.
    let player = PlayerId::new(1);
    let sat = registry
        .sit(
            player,
            vehicle,
            DRIVER,
            Some([20.0, 21.0, 0.0]),
            false,
            start,
        )
        .unwrap();
    assert!(sat.happenings.contains(&Happening::Left {
        player: entities::holder(walker),
        entity: vehicle,
        seat: DRIVER
    }));
    let taken = registry.get(vehicle).unwrap();
    assert_eq!(taken.origin, Origin::Player(player));
    assert!(
        registry.get(walker).unwrap().ambient(),
        "the pedestrian stays the streets'"
    );
}

/// Every seat's occupant comes with its car; people in cars count with the car, not against a
/// cell's or a game's pedestrians (only the server's own limit); a seat the protocol does not
/// have, or one taken, is refused.
#[test]
fn every_seat_comes_with_its_car_and_counts_with_it() {
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    registry.maintain(Instant::now(), &[at(1, 10.0, 10.0)], lifetimes());
    let here = Some([10.0, 10.0, 0.0]);
    // A bus full: the driver and fifteen passengers, more than the cell's 4 pedestrians and the
    // game's 6.
    let mut proposal = vec![car(1, 20.0, 20.0)];
    for seat in DRIVER..MAX_SEAT {
        proposal.push(Ambient {
            seat: Some((1, seat)),
            ..ped(100 + (seat + 1) as u32, 20.0, 20.0)
        });
    }
    let answers = settle(&mut registry, one, here, &proposal, LIMITS);
    assert!(
        answers.iter().all(|a| matches!(a, Answer::Accepted(..))),
        "{answers:?}"
    );
    let Answer::Accepted(_, bus) = answers[0] else {
        panic!("{answers:?}");
    };
    for answer in &answers[1..] {
        let Answer::Accepted(reference, ped) = answer else {
            unreachable!()
        };
        let seat = (*reference - 100) as i8 - 1;
        assert_eq!(registry.seat_of(entities::holder(*ped)), Some((bus, seat)));
    }
    // The cell's pedestrians on foot are still none: four walk in.
    let walkers: Vec<Ambient> = (0..5)
        .map(|i| ped(200 + i, 30.0 + 5.0 * i as f32, 30.0))
        .collect();
    let answers = settle(&mut registry, one, here, &walkers, LIMITS);
    assert_eq!(
        answers.last(),
        Some(&Answer::Refused(204, Refusal::Limit)),
        "{answers:?}"
    );
    assert_eq!(
        answers
            .iter()
            .filter(|a| matches!(a, Answer::Accepted(..)))
            .count(),
        4
    );
    // A seat past the last, and a seat taken.
    let answers = settle(
        &mut registry,
        one,
        here,
        &[
            car(1, -20.0, 20.0),
            Ambient {
                seat: Some((1, MAX_SEAT + 1)),
                ..ped(2, -20.0, 20.0)
            },
            Ambient {
                seat: Some((1, 0)),
                ..ped(3, -20.0, 20.0)
            },
            Ambient {
                seat: Some((1, 0)),
                ..ped(4, -20.0, 20.0)
            },
        ],
        LIMITS,
    );
    assert_eq!(answers[1], Answer::Refused(2, Refusal::Seat));
    assert!(matches!(answers[2], Answer::Accepted(3, _)));
    assert_eq!(answers[3], Answer::Refused(4, Refusal::Taken));
}

/// Someone in a car that was refused is refused as the car was: the game deletes them together,
/// or keeps them together.
#[test]
fn people_in_a_refused_car_are_refused_as_it_was() {
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    let players = [at(1, 10.0, 10.0), at(2, 300.0, 10.0)];
    registry.maintain(Instant::now(), &players, lifetimes());
    let here = Some([10.0, 10.0, 0.0]);
    let answers = settle(
        &mut registry,
        one,
        here,
        &[
            // Too far, and in player 2's cell.
            car(1, 10.0, 200.0),
            Ambient {
                seat: Some((1, DRIVER)),
                ..ped(2, 10.0, 200.0)
            },
            car(3, 150.0, 20.0),
            Ambient {
                seat: Some((3, 1)),
                ..ped(4, 150.0, 20.0)
            },
        ],
        LIMITS,
    );
    assert_eq!(
        answers,
        [
            Answer::Refused(1, Refusal::TooFar),
            Answer::Refused(3, Refusal::NotYours),
            Answer::Refused(2, Refusal::TooFar),
            Answer::Refused(4, Refusal::NotYours),
        ]
    );
}

/// A parked car is proposed like any other, empty, and keeps its flag; a flag the protocol does
/// not know is dropped.
#[test]
fn a_parked_car_is_taken_empty_and_stays_parked() {
    use romevi_session::entity::status;
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    registry.maintain(Instant::now(), &[at(1, 10.0, 10.0)], lifetimes());
    let parked = Ambient {
        flags: status::PARKED | 0x8000,
        ..car(1, 20.0, 20.0)
    };
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[parked, car(2, 40.0, 20.0)],
        LIMITS,
    );
    let [Answer::Accepted(1, parked), Answer::Accepted(2, moving)] = answers[..] else {
        panic!("{answers:?}");
    };
    let flags = |id| registry.get(id).unwrap().body.unpack().unwrap().flags;
    assert_eq!(flags(parked), status::PARKED);
    assert_eq!(flags(moving), 0);
    assert!(registry.get(parked).unwrap().seats.is_empty());
    // Parked cars count against the cell's parked cars, apart from the traffic: the cell holds
    // 2 of each.
    let parked_car = |reference, x| Ambient {
        flags: status::PARKED,
        ..car(reference, x, 20.0)
    };
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[
            parked_car(3, 60.0),
            parked_car(4, 80.0),
            car(5, 100.0, 20.0),
        ],
        LIMITS,
    );
    let [
        Answer::Accepted(3, _),
        Answer::Refused(4, Refusal::Limit),
        Answer::Accepted(5, _),
    ] = answers[..]
    else {
        panic!("{answers:?}");
    };
}

#[test]
fn an_appearance_is_kept_as_its_kind_has_it_and_told_in_its_bucket() {
    use romevi_session::packet::Appearance;
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    registry.maintain(Instant::now(), &[at(1, 10.0, 10.0)], lifetimes());
    // Each kind keeps only its own part; dirt past 1 or not a number is not dirt,
    // and a plate the rule refuses is no plate.
    let both = Appearance {
        outfit: 0xABCD,
        dirt: Some(0.35),
        plate: Some("AB 123".into()),
    };
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[
            Ambient {
                appearance: both.clone(),
                ..ped(1, 20.0, 20.0)
            },
            Ambient {
                appearance: both,
                ..car(2, 30.0, 20.0)
            },
            Ambient {
                appearance: Appearance {
                    outfit: 0,
                    dirt: Some(f32::NAN),
                    plate: Some("lower".into()),
                },
                ..car(3, 40.0, 20.0)
            },
            Ambient {
                appearance: Appearance {
                    outfit: 0,
                    dirt: Some(1.5),
                    plate: None,
                },
                ..ped(4, 50.0, 20.0)
            },
        ],
        LIMITS,
    );
    // Cars are settled first: the answers by reference.
    let taken: BTreeMap<u32, EntityId> = answers
        .iter()
        .filter_map(|answer| match answer {
            Answer::Accepted(reference, id) => Some((*reference, *id)),
            Answer::Refused(..) => None,
        })
        .collect();
    assert_eq!(taken.len(), 4, "{answers:?}");
    let (walker, car, muddy, plain) = (taken[&1], taken[&2], taken[&3], taken[&4]);
    let appearance = |id| registry.get(id).unwrap().appearance.clone();
    assert_eq!(
        appearance(walker),
        Appearance {
            outfit: 0xABCD,
            dirt: None,
            plate: None,
        }
    );
    assert_eq!(
        appearance(car),
        Appearance {
            outfit: 0,
            dirt: Some(0.35),
            plate: Some("AB 123".into()),
        }
    );
    // The car's detail has its dirt (in steps) and plate; a car whose dirt was no number and
    // whose plate was no plate has neither.
    let detail = |id| registry.get(id).unwrap().detail.vehicle_detail();
    let plate = romevi_session::plate::Plate::new("AB 123").ok();
    assert_eq!((detail(car).dirt, detail(car).plate), (Some(70), plate));
    assert_eq!((detail(muddy).dirt, detail(muddy).plate), (None, None));
    assert!(appearance(muddy).is_empty());
    assert!(appearance(plain).is_empty());
    // Told only of the streets' own in the asker's bucket; an unknown id, or something not the
    // streets', is left out.
    registry.get_mut(plain).unwrap().bucket = 7;
    let resource = registry
        .create_with(
            Kind::Vehicle,
            0xC0FFEE,
            &car_body(),
            Origin::Resource("garage".into()),
            Detail::None,
        )
        .unwrap();
    let ids = [walker, car, muddy, plain, resource].map(|id| id.get());
    let told = appearances(&registry, 0, &[ids.as_slice(), &[u32::MAX, 0]].concat());
    assert_eq!(
        told,
        [
            (walker.get(), 0xABCD, None),
            (car.get(), 0, Some(0.35)),
            (muddy.get(), 0, None),
        ]
    );
    assert_eq!(appearances(&registry, 7, &ids), [(plain.get(), 0, None)]);
}

fn car_body() -> Body {
    Body {
        position: [0.0; 3],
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
fn the_streets_own_go_when_nobody_is_near_quietly() {
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    let start = Instant::now();
    registry.maintain(start, &[at(1, 10.0, 10.0)], lifetimes());
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[ped(1, 20.0, 20.0)],
        LIMITS,
    );
    let [Answer::Accepted(_, id)] = answers[..] else {
        panic!("{answers:?}");
    };
    // The player walks 400 m away: the ped stays through the grace, then goes, untold.
    let far = [at(1, 410.0, 10.0)];
    let step = entities::MAINTAIN_EVERY;
    registry.maintain(start + step, &far, lifetimes());
    assert!(registry.get(id).is_some());
    let happened = registry.maintain(start + step + GRACE, &far, lifetimes());
    assert!(registry.get(id).is_none());
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. } | Happening::Simulator { .. })),
        "{happened:?}"
    );
    assert!(registry.simulated_by(one).is_empty());
    let _ = Removal::Unseen;
}

#[test]
fn the_cell_s_populator_takes_over_what_it_shows() {
    let mut registry = Registry::default();
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    let start = Instant::now();
    let step = entities::MAINTAIN_EVERY;
    registry.maintain(start, &[at(1, 10.0, 10.0), at(2, 140.0, 10.0)], lifetimes());
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[ped(1, 100.0, 20.0)],
        LIMITS,
    );
    let [Answer::Accepted(_, id)] = answers[..] else {
        panic!("{answers:?}");
    };
    // Player 1 leaves the world: the cell is player 2's, and so is the ped.
    let players = [
        Presence {
            active: false,
            ..at(1, 10.0, 10.0)
        },
        at(2, 140.0, 10.0),
    ];
    registry.maintain(start + step, &players, lifetimes());
    assert_eq!(registry.streets.populator(0, (0, 0)), Some(two));
    assert_eq!(registry.get(id).unwrap().simulator, Some(two));
    assert_eq!(registry.simulated_by(two), [id]);
    assert!(registry.simulated_by(one).is_empty());
}

/// Four players standing together: the one that populates their cells proposes the crowd's
/// pedestrians, and the registry spreads them over the four games, a few a round, each within
/// its limit, and then leaves them where they are.
#[test]
fn a_crowd_s_streets_are_spread_over_its_games_and_stay_put() {
    let mut registry = Registry::default();
    let limits = Limits {
        cell_peds: 32,
        cell_vehicles: 8,
        cell_parked: 8,
        player_peds: 8,
        player_vehicles: 8,
        player_parked: 8,
        closed: false,
    };
    let lifetimes = Lifetimes {
        streets: limits,
        ..Lifetimes::default()
    };
    let start = Instant::now();
    let step = entities::MAINTAIN_EVERY;
    let crowd = [
        at(1, 10.0, 10.0),
        at(2, 12.0, 10.0),
        at(3, 10.0, 14.0),
        at(4, 15.0, 12.0),
    ];
    registry.maintain(start, &crowd[..1], lifetimes);
    registry.maintain(start + step, &crowd, lifetimes);
    let one = PlayerId::new(1);
    assert_eq!(registry.streets.populator(0, (0, 0)), Some(one));
    let walkers: Vec<Ambient> = (0..8)
        .map(|i| ped(i, 20.0 + 5.0 * i as f32, 30.0))
        .collect();
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &walkers,
        limits,
    );
    assert!(answers.iter().all(|a| matches!(a, Answer::Accepted(..))));
    assert_eq!(
        registry.simulated_by(one).len(),
        8,
        "the proposer has them all"
    );
    let simulators = |registry: &Registry| -> Vec<usize> {
        (1..=4)
            .map(|id| registry.simulated_by(PlayerId::new(id)).len())
            .collect()
    };
    // Spread round by round, until each game simulates about as many as the others.
    let mut round = start + 2 * step;
    for _ in 0..8 {
        registry.maintain(round, &crowd, lifetimes);
        round += step;
    }
    let loads = simulators(&registry);
    assert_eq!(loads.iter().sum::<usize>(), 8, "{loads:?}");
    let (most, least) = (*loads.iter().max().unwrap(), *loads.iter().min().unwrap());
    assert!(most - least < entities::SPREAD_MARGIN, "{loads:?}");
    assert!(most < 8, "{loads:?}");
    // From then on nothing changes hands while nobody moves.
    let before: Vec<(EntityId, Option<PlayerId>, u32)> = registry
        .all()
        .map(|e| (e.id, e.simulator, e.generation))
        .collect();
    for _ in 0..20 {
        registry.maintain(round, &crowd, lifetimes);
        round += step;
    }
    let after: Vec<(EntityId, Option<PlayerId>, u32)> = registry
        .all()
        .map(|e| (e.id, e.simulator, e.generation))
        .collect();
    assert_eq!(before, after, "no flipping");
    // A game's limit holds: player 1 proposes 8 more; spread, nobody simulates more than 8.
    let more: Vec<Ambient> = (8..16)
        .map(|i| ped(i, 20.0 + 5.0 * (i - 8) as f32, 60.0))
        .collect();
    let answers = settle(&mut registry, one, Some([10.0, 10.0, 0.0]), &more, limits);
    let taken = answers
        .iter()
        .filter(|a| matches!(a, Answer::Accepted(..)))
        .count();
    for _ in 0..20 {
        registry.maintain(round, &crowd, lifetimes);
        round += step;
    }
    let loads = simulators(&registry);
    assert_eq!(loads.iter().sum::<usize>(), 8 + taken, "{loads:?}");
    assert!(loads.iter().all(|n| *n <= 8), "{loads:?}");
    // A game that walks away gives its share up, to the least loaded of the others.
    let two = PlayerId::new(2);
    let mine = registry.simulated_by(two);
    assert!(!mine.is_empty());
    let mut moved = crowd;
    moved[1] = at(2, 600.0, 10.0);
    registry.maintain(round, &moved, lifetimes);
    assert!(registry.simulated_by(two).is_empty());
    for id in mine {
        let simulator = registry.get(id).unwrap().simulator;
        assert!(simulator.is_some_and(|s| s != two), "{simulator:?}");
    }
}

/// Each routing bucket has its own cells, its own street entities and its own rules: two players
/// at one place in two buckets both populate it, a bucket without population has no cells, and
/// one in `strict` lockdown takes no proposal.
#[test]
fn each_routing_bucket_has_its_own_streets() {
    use crate::world::routing::{Lockdown, Sky};
    let mut registry = Registry::default();
    let start = Instant::now();
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    registry.routing.put(two, 5, Sky::NOON, start);
    let players = [at(1, 10.0, 10.0), at(2, 10.0, 10.0)];
    let cells = told(&registry.maintain(start, &players, lifetimes()));
    assert!(cells[&1].contains(&(0, 0)) && cells[&2].contains(&(0, 0)));
    assert_eq!(registry.streets.populator(0, (0, 0)), Some(one));
    assert_eq!(registry.streets.populator(5, (0, 0)), Some(two));
    // The same pedestrian in both: no double, each in its bucket.
    let here = Some([10.0, 10.0, 0.0]);
    let accepted = |answers: Vec<Answer>| match answers[..] {
        [Answer::Accepted(_, id)] => id,
        _ => panic!("{answers:?}"),
    };
    let ours = accepted(settle(
        &mut registry,
        one,
        here,
        &[ped(1, 20.0, 20.0)],
        LIMITS,
    ));
    let theirs = accepted(settle(
        &mut registry,
        two,
        here,
        &[ped(1, 20.0, 20.0)],
        LIMITS,
    ));
    assert_eq!(registry.get(ours).unwrap().bucket, 0);
    assert_eq!(registry.get(theirs).unwrap().bucket, 5);
    // Strict lockdown: nothing of the game's streets.
    registry
        .routing
        .set_lockdown(5, Lockdown::Strict, Sky::NOON, start);
    assert_eq!(
        settle(&mut registry, two, here, &[ped(2, 30.0, 20.0)], LIMITS),
        [Answer::Refused(2, Refusal::Resource)]
    );
    // Population off in bucket 5: its game populates nothing, and is told its streets are
    // empty (not shared: nothing is there to share); bucket 0 goes on as before.
    registry.routing.set_population(5, false, Sky::NOON, start);
    let later = start + entities::MAINTAIN_EVERY;
    let happened = registry.maintain(later, &players, lifetimes());
    let closed = happened.iter().find_map(|h| match h {
        Happening::Populate {
            player,
            cells,
            limits,
        } if *player == two => Some((cells.clone(), *limits)),
        _ => None,
    });
    assert_eq!(closed, Some((Vec::new(), Limits::CLOSED)));
    assert!(!Limits::CLOSED.on() && Limits::CLOSED.closed);
    assert_eq!(registry.streets.populator(5, (0, 0)), None);
    assert_eq!(registry.streets.populator(0, (0, 0)), Some(one));
    assert!(
        !told(&happened).contains_key(&1),
        "nothing changed for player 1"
    );
    // Player 2 back in bucket 0: bucket 5's pedestrian has nobody of its bucket to simulate it.
    registry.routing.put(two, 0, Sky::NOON, later);
    registry.maintain(later + entities::MAINTAIN_EVERY, &players, lifetimes());
    let simulator = registry.get(theirs).map(|e| e.simulator);
    assert!(matches!(simulator, None | Some(None)), "{simulator:?}");
}

/// What the owner's settings mean: both cell limits at 0 turn sharing off everywhere, whatever a
/// resource does to a routing bucket; a bucket without population is told it is empty, so its
/// games spawn nothing and remove their own population, and nothing is shared there.
#[test]
fn zero_cell_limits_turn_sharing_off_and_a_closed_bucket_is_empty() {
    use crate::world::routing::Sky;
    let event = |cells: &[(i32, i32)], limits: Limits| {
        let romevi_session::Order::Streets(streets) = populate_order(cells, limits) else {
            panic!("the streets' order");
        };
        streets
    };
    // The owner's case: `street_cell_peds 0`, `street_cell_vehicles 0`, and a resource turned a
    // bucket's population off.
    let off = Limits {
        player_peds: 48,
        player_vehicles: 32,
        ..Limits::default()
    };
    assert!(!off.on());
    let closed = event(&[], Limits::CLOSED);
    assert_eq!((closed.on, closed.empty), (false, true));
    let open = event(&[], off);
    assert_eq!((open.on, open.empty), (false, false));
    let shared = event(&[(0, 0)], LIMITS);
    assert_eq!((shared.on, shared.empty), (true, false));
    assert_eq!(shared.cells, [(0, 0)]);

    let mut registry = Registry::default();
    let start = Instant::now();
    let two = PlayerId::new(2);
    registry.routing.put(two, 5, Sky::NOON, start);
    registry.routing.set_population(5, false, Sky::NOON, start);
    let players = [at(1, 10.0, 10.0), at(2, 10.0, 10.0)];
    let off_lifetimes = Lifetimes {
        streets: off,
        ..Lifetimes::default()
    };
    let happened = registry.maintain(start, &players, off_lifetimes);
    // Player 1 (bucket 0, sharing off) is told nothing: its streets are its own. Player 2 (the
    // closed bucket) is told its streets are empty.
    assert_eq!(told_of(&happened, 1), None);
    assert_eq!(told_of(&happened, 2), Some((Vec::new(), Limits::CLOSED)));
    assert_eq!(registry.streets.populator(0, (0, 0)), None);
    // Nothing is taken with sharing off, in either bucket.
    for player in [1, 2] {
        assert_eq!(
            settle(
                &mut registry,
                PlayerId::new(player),
                Some([10.0, 10.0, 0.0]),
                &[ped(1, 20.0, 20.0)],
                off
            ),
            [Answer::Refused(1, Refusal::NotYours)]
        );
    }
    // The same closed bucket with sharing on: still empty, still nothing shared there, and
    // bucket 0 is populated.
    let happened = registry.maintain(start + entities::MAINTAIN_EVERY, &players, lifetimes());
    assert!(told_of(&happened, 1).is_some_and(|(cells, limits)| !cells.is_empty() && limits.on()));
    assert_eq!(told_of(&happened, 2), None, "player 2 was told already");
    assert_eq!(registry.streets.populator(5, (0, 0)), None);
    // Player 2 back in a bucket with population: told it is not empty any more.
    registry.routing.set_population(5, true, Sky::NOON, start);
    let happened = registry.maintain(start + 2 * entities::MAINTAIN_EVERY, &players, lifetimes());
    let (cells, limits) = told_of(&happened, 2).unwrap();
    assert!(!limits.closed && limits.on() && !cells.is_empty());
}

fn told_of(happenings: &[Happening], id: u64) -> Option<(Vec<(i32, i32)>, Limits)> {
    happenings.iter().find_map(|h| match h {
        Happening::Populate {
            player,
            cells,
            limits,
        } if player.get() == id => Some((cells.clone(), *limits)),
        _ => None,
    })
}

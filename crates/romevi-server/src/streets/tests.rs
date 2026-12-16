// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::time::Instant;

use crate::world::entities::{Lifetimes, Removal};

const LIMITS: Limits = Limits {
    cell_peds: 4,
    cell_vehicles: 2,
    player_peds: 6,
    player_vehicles: 3,
    closed: false,
};

fn at(id: u64, x: f32, y: f32) -> Presence {
    Presence {
        id: PlayerId::new(id),
        position: Some([x, y, 0.0]),
        active: true,
    }
}

fn ped(reference: u32, x: f32, y: f32) -> Ambient {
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

fn car(reference: u32, x: f32, y: f32) -> Ambient {
    Ambient {
        kind: Kind::Vehicle.code(),
        model: 0xC0FFEE,
        engine: 1000.0,
        body: 1000.0,
        ..ped(reference, x, y)
    }
}

fn lifetimes() -> Lifetimes {
    Lifetimes {
        streets: LIMITS,
        ..Lifetimes::default()
    }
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
    // Parked cars count against the cell's cars like any other: the cell holds 2.
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[Ambient {
            flags: status::PARKED,
            ..car(3, 60.0, 20.0)
        }],
        LIMITS,
    );
    assert_eq!(answers, [Answer::Refused(3, Refusal::Limit)]);
}

#[test]
fn an_appearance_is_kept_as_its_kind_has_it_and_told_in_its_bucket() {
    use romevi_session::packet::Appearance;
    let mut registry = Registry::default();
    let one = PlayerId::new(1);
    registry.maintain(Instant::now(), &[at(1, 10.0, 10.0)], lifetimes());
    // Each kind keeps only its own part; dirt past 15 or not a number is not dirt.
    let both = Appearance {
        outfit: 0xABCD,
        dirt: Some(3.5),
    };
    let answers = settle(
        &mut registry,
        one,
        Some([10.0, 10.0, 0.0]),
        &[
            Ambient {
                appearance: both,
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
                },
                ..car(3, 40.0, 20.0)
            },
            Ambient {
                appearance: Appearance {
                    outfit: 0,
                    dirt: Some(16.0),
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
    let appearance = |id| registry.get(id).unwrap().appearance;
    assert_eq!(
        appearance(walker),
        Appearance {
            outfit: 0xABCD,
            dirt: None
        }
    );
    assert_eq!(
        appearance(car),
        Appearance {
            outfit: 0,
            dirt: Some(3.5)
        }
    );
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
            json!([walker.get(), 0xABCD, null]),
            json!([car.get(), 0, 3.5]),
            json!([muddy.get(), 0, null]),
        ]
    );
    assert_eq!(
        appearances(&registry, 7, &ids),
        [json!([plain.get(), 0, null])]
    );
}

fn car_body() -> Body {
    Body {
        position: [0.0; 3],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 1000.0,
        body: 1000.0,
        flags: 0,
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
        player_peds: 8,
        player_vehicles: 8,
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

/// Two headless games against a real server on loopback TCP, 100 m apart: their areas overlap.
/// Each is given its own cells, proposes what its population made there, sees the other's
/// once (never twice), and when one leaves, the other takes its cells and what is in them.
/// The first event `name` on `stream`, within 5 s.
fn next(stream: &romevi_session::Listener, name: &str) -> serde_json::Value {
    use romevi_session::Pushed;
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = events.into_iter().find(|event| event.name == name)
        {
            return event.args[0].clone();
        }
    }
    panic!("no {name} came");
}

/// A headless game on loopback TCP, standing at `x` on the x axis.
struct Game {
    connection: romevi_session::Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn join(address: std::net::SocketAddr, name: &str, x: f32) -> Self {
        let mut connection = romevi_session::Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        Self {
            connection,
            sequence: 0,
            x,
        }
    }

    fn sync(&mut self) -> romevi_session::Update {
        self.sequence += 1;
        let pose = romevi_session::Transform::new([self.x, 0.0, 0.0], 0.0).unwrap();
        self.connection
            .synchronize_waiting(
                0,
                self.sequence,
                Some(pose),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap()
    }

    /// Sync until the registry has been looked after since now.
    fn settle(&mut self) -> romevi_session::Update {
        std::thread::sleep(entities::MAINTAIN_EVERY + Duration::from_millis(20));
        self.sync()
    }
}

/// A server on loopback for `capacity` players, serving each connection on its own thread.
fn serve(capacity: usize) -> (crate::Server, std::net::SocketAddr) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    (server, address)
}

#[test]
fn two_games_whose_areas_overlap_share_one_street() {
    use romevi_session::Pushed;
    use romevi_session::packet::ToServer;
    use serde_json::Value;

    let cells = |event: &Value| -> Vec<(i64, i64)> {
        event["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c[0].as_i64().unwrap(), c[1].as_i64().unwrap()))
            .collect()
    };
    type Pairs = Vec<(u64, u64)>;
    let answer = |event: &Value| -> (Pairs, Pairs) {
        let pairs = |key: &str| {
            event[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_u64().unwrap(), p[1].as_u64().unwrap()))
                .collect()
        };
        (pairs("accepted"), pairs("refused"))
    };

    let (_server, address) = serve(4);
    let (mut a, mut b) = (
        Game::join(address, "alice", 10.0),
        Game::join(address, "bob", 110.0),
    );
    let (a_stream, b_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
    );
    let (a_id, b_id) = (a.connection.player_id, b.connection.player_id);
    a.sync();
    b.sync();
    a.settle();
    b.settle();

    // Each game is told its own cells, none of them the other's: A, in the world first, has
    // every cell near it, and keeps them while near (B is not given cell (1, 0), which it
    // stands in).
    let (a_told, b_told) = (
        next(&a_stream, "romevi:streets"),
        next(&b_stream, "romevi:streets"),
    );
    assert_eq!(a_told["on"], true);
    assert_eq!(a_told["size"].as_f64(), Some(f64::from(CELL)));
    assert_eq!(a_told["peds"].as_u64(), Some(u64::from(DEFAULT_CELL_PEDS)));
    let (a_cells, b_cells) = (cells(&a_told), cells(&b_told));
    assert!(a_cells.contains(&(0, 0)) && a_cells.contains(&(1, 0)));
    assert!(b_cells.contains(&(2, 0)));
    assert!(a_cells.iter().all(|cell| !b_cells.contains(cell)));

    // Both games' populations made a pedestrian at x = 40 (cell (0, 0), A's). A's is taken;
    // B's is refused (not B's cell), and B shows A's instead. A's second one there is a double.
    let walker = |reference: u32, x: f32| ped(reference, x, 0.0);
    a.connection
        .push(&ToServer::Street {
            entities: vec![walker(1, 40.0), walker(2, 40.5), walker(3, 60.0)],
        })
        .unwrap();
    let (accepted, refused) = answer(&next(&a_stream, "romevi:street"));
    assert_eq!(accepted.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(refused, [(2, Refusal::Duplicate as u64)]);
    b.connection
        .push(&ToServer::Street {
            entities: vec![walker(1, 40.0), walker(2, 258.0)],
        })
        .unwrap();
    let (b_accepted, refused) = answer(&next(&b_stream, "romevi:street"));
    assert_eq!(refused, [(1, Refusal::NotYours as u64)]);
    assert_eq!(b_accepted.iter().map(|p| p.0).collect::<Vec<_>>(), [2]);
    let a_ped = EntityId::new(accepted[0].1).unwrap();
    let b_ped = EntityId::new(b_accepted[0].1).unwrap();

    // Each sees every one near it once, none twice: B all three, A the two in its cells (B's
    // is past what A's view shows of peds).
    for (game, shown) in [(&mut a, 2), (&mut b, 3)] {
        let view = game.sync();
        let peds: Vec<_> = view
            .entities
            .iter()
            .filter(|e| e.kind == Kind::Ped)
            .collect();
        assert_eq!(peds.len(), shown, "{peds:?}");
        for (i, one) in peds.iter().enumerate() {
            for other in &peds[i + 1..] {
                assert!(entities::distance(one.body.position, other.body.position) > DUPLICATE);
            }
        }
        let seen = view.entities.iter().find(|e| e.id == a_ped).unwrap();
        assert_eq!(seen.simulator, Some(a_id));
        assert!(seen.street, "a game knows the streets' own");
        if let Some(seen) = view.entities.iter().find(|e| e.id == b_ped) {
            assert_eq!(seen.simulator, Some(b_id));
        }
    }

    // A leaves the server: B is given A's cells and takes over what is in them.
    drop(a_stream);
    drop(a);
    let mut taken = None;
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        b.settle();
        if let Some(Pushed::Events(events)) = b_stream.wait(Duration::from_millis(50))
            && let Some(event) = events.iter().find(|e| e.name == "romevi:streets")
        {
            taken = Some(cells(&event.args[0]));
            break;
        }
    }
    let taken = taken.expect("B is told its new cells");
    assert!(
        taken.contains(&(0, 0)) && taken.contains(&(1, 0)),
        "{taken:?}"
    );
    let view = b.settle();
    let seen = view.entities.iter().find(|e| e.id == a_ped).unwrap();
    assert_eq!(seen.simulator, Some(b_id), "B simulates A's pedestrian now");
    // B may populate A's old cell now; the pedestrian there is still the only one.
    b.connection
        .push(&ToServer::Street {
            entities: vec![walker(4, 40.3)],
        })
        .unwrap();
    let (_, refused) = answer(&next(&b_stream, "romevi:street"));
    assert_eq!(refused, [(4, Refusal::Duplicate as u64)]);
}

/// Three headless games standing together on loopback TCP. The first in the world populates
/// their cells and proposes the crowd's pedestrians; the server spreads their simulation over
/// the three games, each game's view says which game simulates each, and every game sees each
/// pedestrian once.
#[test]
fn a_crowd_of_games_shares_the_simulation_of_its_street() {
    use romevi_session::packet::ToServer;

    let (_server, address) = serve(4);
    let mut a = Game::join(address, "alice", 10.0);
    let a_stream = a.connection.listen().unwrap();
    a.sync();
    a.settle();
    let told = next(&a_stream, "romevi:streets");
    assert!(
        told["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c[0] == 0 && c[1] == 0)
    );
    // B and C join while A keeps syncing: a game silent for two seconds is out of the world, and
    // its cells go to another, so slow joins must not leave A silent.
    let (mut b, mut c) = std::thread::scope(|scope| {
        let bob = scope.spawn(|| Game::join(address, "bob", 12.0));
        let carol = scope.spawn(|| Game::join(address, "carol", 14.0));
        while !(bob.is_finished() && carol.is_finished()) {
            a.sync();
            std::thread::sleep(Duration::from_millis(200));
        }
        (bob.join().unwrap(), carol.join().unwrap())
    });
    b.sync();
    c.sync();
    let ids = [
        a.connection.player_id,
        b.connection.player_id,
        c.connection.player_id,
    ];
    // A stays in the world while the others join (a slow join must not leave it idle long enough
    // to lose its cells), and the registry looks after the three before A proposes.
    a.settle();
    // A's population made nine pedestrians around the crowd, in cell (0, 0).
    a.connection
        .push(&ToServer::Street {
            entities: (0..9)
                .map(|i| ped(i, 20.0 + 10.0 * i as f32, 30.0))
                .collect(),
        })
        .unwrap();
    let answer = next(&a_stream, "romevi:street");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 9, "{answer}");
    // A few rounds: the three games share them.
    for _ in 0..6 {
        a.settle();
        b.sync();
        c.sync();
    }
    for game in [&mut a, &mut b, &mut c] {
        let view = game.sync();
        let peds: Vec<_> = view
            .entities
            .iter()
            .filter(|e| e.kind == Kind::Ped)
            .collect();
        assert_eq!(peds.len(), 9, "each game sees every one, once");
        let mut by: BTreeMap<PlayerId, usize> = BTreeMap::new();
        for ped in &peds {
            assert!(ped.street);
            *by.entry(ped.simulator.expect("simulated")).or_default() += 1;
        }
        assert_eq!(by.len(), 3, "spread over the three games: {by:?}");
        for id in ids {
            let n = by.get(&id).copied().unwrap_or(0);
            assert!((1..entities::SPREAD_MARGIN + 3).contains(&n), "{by:?}");
        }
    }
}

/// A model a resource keeps out of the streets is refused (`Refusal::Resource`), and a car goes
/// with its driver either way; a model let back in is taken.
#[test]
fn a_model_kept_out_of_the_streets_is_refused_with_its_car() {
    use romevi_session::packet::ToServer;

    let (server, address) = serve(4);
    let mut a = Game::join(address, "alice", 10.0);
    let stream = a.connection.listen().unwrap();
    a.sync();
    a.settle();
    next(&stream, "romevi:streets");
    server
        .shared
        .set_street_model_allowed("tidy", Some(0xBEEF), false);
    let driver = Ambient {
        seat: Some((1, DRIVER)),
        ..ped(2, 30.0, 30.0)
    };
    let walker = Ambient {
        model: 0xFEED,
        ..ped(3, 60.0, 30.0)
    };
    a.connection
        .push(&ToServer::Street {
            entities: vec![car(1, 30.0, 30.0), driver, walker],
        })
        .unwrap();
    let answer = next(&stream, "romevi:street");
    let refused: Vec<(u64, u64)> = answer["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_u64().unwrap(), p[1].as_u64().unwrap()))
        .collect();
    let code = Refusal::Resource as u64;
    assert_eq!(refused, [(1, code), (2, code)], "{answer}");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 1, "{answer}");
    // Let back in: taken.
    server
        .shared
        .set_street_model_allowed("tidy", Some(0xBEEF), true);
    a.connection
        .push(&ToServer::Street {
            entities: vec![
                car(4, 90.0, 30.0),
                Ambient {
                    seat: Some((4, DRIVER)),
                    ..ped(5, 90.0, 30.0)
                },
            ],
        })
        .unwrap();
    let answer = next(&stream, "romevi:street");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 2, "{answer}");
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
        populate_event(cells, limits).unwrap().args[0].clone()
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
    assert_eq!(
        (closed["on"].as_bool(), closed["empty"].as_bool()),
        (Some(false), Some(true))
    );
    let open = event(&[], off);
    assert_eq!(
        (open["on"].as_bool(), open["empty"].as_bool()),
        (Some(false), Some(false))
    );
    let shared = event(&[(0, 0)], LIMITS);
    assert_eq!(
        (shared["on"].as_bool(), shared["empty"].as_bool()),
        (Some(true), Some(false))
    );
    assert_eq!(shared["cells"], json!([[0, 0]]));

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

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::collections::BTreeMap;

use romevi_session::{
    PlayerId, Transform, datagram,
    entity::{EntityId, Kind},
    state::{Baselines, MAX_VIEW, Packed, Seen, View},
};

use crate::world::entities::Registry;
use romevi_session::entity::{Body, Take, take};

use crate::world::entities::Origin;

const ME: PlayerId = PlayerId::new(1);

fn at(x: f32) -> Option<Transform> {
    Some(Transform::new([x, 0.0, 0.0], 0.0).unwrap())
}

const HEADER: Header = Header {
    time: 0,
    revision: 1,
    epoch: 0,
};

/// What a game makes of the views it is sent.
#[derive(Default)]
struct Game {
    views: Baselines<Seen>,
    newest: u32,
}

impl Game {
    fn read(&mut self, bytes: &[u8]) -> View {
        let view = View::decode(bytes, |n| self.views.get(n)).unwrap();
        let base = (view.base != 0)
            .then(|| self.views.get(view.base))
            .flatten();
        self.views.keep(view.number, view.seen(base.as_ref()));
        self.newest = view.number;
        view
    }

    fn known(&self) -> Seen {
        self.views.get(self.newest).unwrap()
    }
}

fn car(registry: &mut Registry, x: f32) -> EntityId {
    registry
        .create(
            Kind::Vehicle,
            7,
            &Body::at([x, 0.0, 0.0], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap()
}

#[test]
fn players_enter_near_and_leave_only_well_beyond() {
    let (a, b) = (PlayerId::new(2), PlayerId::new(3));
    let none = Registry::default();
    let mut viewer = Viewer::default();
    viewer.view(
        ME,
        at(0.0),
        (&[(a, at(260.0)), (b, at(10.0))], &none),
        HEADER,
        0,
    );
    assert_eq!(viewer.shown().iter().copied().collect::<Vec<_>>(), [b]);
    viewer.view(
        ME,
        at(0.0),
        (&[(a, at(240.0)), (b, at(10.0))], &none),
        HEADER,
        0,
    );
    assert!(viewer.shown().contains(&a));
    // Between the two radii a player in view stays.
    viewer.view(
        ME,
        at(0.0),
        (&[(a, at(270.0)), (b, at(10.0))], &none),
        HEADER,
        0,
    );
    assert!(viewer.shown().contains(&a));
    viewer.view(
        ME,
        at(0.0),
        (&[(a, at(280.0)), (b, at(10.0))], &none),
        HEADER,
        0,
    );
    assert!(!viewer.shown().contains(&a));
    // A viewer without a pose sees nobody.
    viewer.view(ME, None, (&[(b, at(10.0))], &none), HEADER, 0);
    assert!(viewer.shown().is_empty());
}

#[test]
fn a_crowd_beyond_what_a_view_lists_gives_the_nearest_and_deltas_stay_readable() {
    let none = Registry::default();
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let crowd: Vec<(PlayerId, Option<Transform>)> = (0..100u64)
        .map(|i| (PlayerId::new(i + 2), at(1.0 + i as f32)))
        .collect();
    let first = viewer.view(ME, at(0.0), (&crowd, &none), HEADER, 0);
    let view = game.read(&first);
    assert_eq!(view.players.len(), MAX_VIEW);
    assert_eq!(view.players[0].0, PlayerId::new(2), "the nearest first");
    assert_eq!(viewer.shown().len(), MAX_VIEW);
    // They move; deltas against what the game confirmed read as they should.
    let moved: Vec<_> = crowd
        .iter()
        .map(|(id, _)| (*id, at(101.0 - (id.get() - 2) as f32)))
        .collect();
    for ack in [1, 2] {
        let bytes = viewer.view(ME, at(0.0), (&moved, &none), HEADER, ack);
        let view = game.read(&bytes);
        assert_eq!(view.players.len(), MAX_VIEW);
        assert_eq!(view.players[0].0, PlayerId::new(101));
    }
}

#[test]
fn views_are_deltas_against_what_the_game_confirmed() {
    let a = PlayerId::new(2);
    let none = Registry::default();
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let first = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 0);
    assert_eq!(game.read(&first).base, 0);
    // Confirmed: the next is a delta, and a still player costs two bytes.
    let second = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 1);
    let view = game.read(&second);
    assert_eq!(view.base, 1);
    assert_eq!(second.len(), first.len() - (12 + 2 + 6 + 3 + 8 + 1 + 1));
    assert_eq!(view.players[0].1, Some(Packed::pack(at(5.0).unwrap())));
    // A confirmation the server no longer has gets a full view.
    let third = viewer.view(ME, at(0.0), (&[(a, at(5.0))], &none), HEADER, 999);
    assert_eq!(game.read(&third).base, 0);
    assert_eq!(third.len(), first.len());
}

#[test]
fn entities_come_and_go_with_range_and_cost_nothing_at_rest() {
    let mut registry = Registry::default();
    let near = car(&mut registry, 100.0);
    let edge = car(&mut registry, 260.0);
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let first = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
    let view = game.read(&first);
    assert_eq!(view.entities.len(), 1);
    assert!(game.known().entities.contains_key(&near));
    // Confirmed and at rest: nothing more.
    let rest = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 1);
    assert!(game.read(&rest).entities.is_empty());
    assert_eq!(rest.len(), 34 + 2);
    // Walking toward the edge: it enters at 250 m, stays to 275 m, then is forgotten.
    viewer.view(ME, at(15.0), (&[], &registry), HEADER, 2);
    assert!(viewer.entities_in_range().contains(&edge));
    viewer.view(ME, at(-10.0), (&[], &registry), HEADER, 2);
    assert!(viewer.entities_in_range().contains(&edge));
    let gone = viewer.view(ME, at(-20.0), (&[], &registry), HEADER, 2);
    assert!(!viewer.entities_in_range().contains(&edge));
    // The game confirmed view 2, which did not have it: nothing to forget.
    game.read(&gone);
    assert!(!game.known().entities.contains_key(&edge));
    // Deleted while known: the game is told to forget it.
    let number = game.newest;
    registry.remove(near);
    let deleted = viewer.view(ME, at(0.0), (&[], &registry), HEADER, number);
    let view = game.read(&deleted);
    assert_eq!(view.entities, vec![(near, None)]);
    assert!(game.known().entities.is_empty());
}

#[test]
fn each_kind_has_its_range_and_its_share_of_a_full_view() {
    use romevi_session::entity::{Detail, ObjectDetail, PedDetail, Role};
    let mut registry = Registry::default();
    let make = |registry: &mut Registry, kind: Kind, x: f32| {
        let detail = match kind {
            Kind::Vehicle => Detail::None,
            Kind::Ped => Detail::Ped(PedDetail::default()),
            Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
        };
        registry
            .create_with(
                kind,
                7,
                &Body::at([x, 0.0, 0.0], 0.0),
                Origin::Resource("test".into()),
                detail,
            )
            .unwrap()
    };
    // At 220 m: a vehicle is in range, a ped and an object are not.
    let far: Vec<EntityId> = [Kind::Vehicle, Kind::Ped, Kind::Object]
        .into_iter()
        .map(|kind| make(&mut registry, kind, 220.0))
        .collect();
    // Many of each nearby: more than one view carries.
    let mut near = BTreeMap::new();
    for n in 0..40 {
        for kind in [Kind::Vehicle, Kind::Ped, Kind::Object] {
            near.insert(make(&mut registry, kind, n as f32), kind);
        }
    }
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
    assert!(bytes.len() <= datagram::CHUNK, "{}", bytes.len());
    let view = game.read(&bytes);
    let count = |kind: Kind| {
        view.entities
            .iter()
            .filter(|(id, _)| near.get(id) == Some(&kind))
            .count()
    };
    // Each kind gets some of a full view, though the nearest of all are of every kind.
    let (cars, peds, objects) = (count(Kind::Vehicle), count(Kind::Ped), count(Kind::Object));
    assert!(
        cars > 0 && peds > 0 && objects > 0,
        "{cars} {peds} {objects}"
    );
    assert!(cars >= objects, "vehicles have the larger share");
    let mut ack = view.number;
    for _ in 0..20 {
        let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
        ack = game.read(&bytes).number;
    }
    let known = game.known();
    assert!(known.entities.contains_key(&far[0]), "a vehicle at 220 m");
    assert!(!known.entities.contains_key(&far[1]), "not a ped");
    assert!(!known.entities.contains_key(&far[2]), "not an object");
    assert_eq!(
        known.entities.len(),
        near.len() + 1,
        "everything near, in turn"
    );
}

#[test]
fn a_view_takes_what_fits_the_most_pressing_first_and_the_rest_in_turn() {
    let mut registry = Registry::default();
    let mut cars: Vec<EntityId> = (0..40).map(|n| car(&mut registry, n as f32)).collect();
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let mut ack = 0;
    let mut rounds = 0;
    while game
        .views
        .latest()
        .is_none_or(|_| game.known().entities.len() < cars.len())
    {
        let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
        assert!(bytes.len() <= datagram::CHUNK, "{}", bytes.len());
        let view = game.read(&bytes);
        ack = view.number;
        rounds += 1;
        assert!(rounds < 10);
    }
    assert!(rounds > 1, "40 vehicles do not fit one datagram");
    // The nearest came first.
    cars.sort();
    assert!(game.views.get(1).unwrap().entities.contains_key(&cars[0]));
    // The vehicle the viewer drives is sent before everything nearer.
    let driven = car(&mut registry, 200.0);
    let now = std::time::Instant::now();
    registry.sit(ME, driven, -1, None, true, now).unwrap();
    for id in &cars {
        registry
            .change(*id, Take::ALL, |body| {
                body.position[2] = 1.0;
                body.rotation = [1.0, 2.0, 3.0];
                body.velocity = [1.0, 2.0, 3.0];
            })
            .unwrap();
    }
    let bytes = viewer.view(ME, at(0.0), (&[], &registry), HEADER, ack);
    let view = game.read(&bytes);
    assert_eq!(view.entities[0].0, driven);
    assert!(view.entities.len() < cars.len());
}

#[test]
fn the_simulator_is_not_sent_its_own_motion_unless_the_server_overrides_it() {
    let mut registry = Registry::default();
    let id = car(&mut registry, 10.0);
    let now = std::time::Instant::now();
    registry.sit(ME, id, -1, None, true, now).unwrap();
    let mut viewer = Viewer::default();
    let mut game = Game::default();
    let first = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0);
    let view = game.read(&first);
    assert_eq!(view.entities[0].1.as_ref().unwrap().simulator, ME.get());
    // Its game drives it on: the server takes the reports, and sends none of it back.
    let generation = registry.get(id).unwrap().generation;
    let mut body = registry.get(id).unwrap().body;
    body.position[0] = 20.0f32.to_bits();
    assert!(registry.report(
        ME,
        1,
        &romevi_session::entity::Report {
            id,
            generation,
            body
        }
    ));
    let quiet = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 1);
    assert!(game.read(&quiet).entities.is_empty());
    // Someone else's view has it moving.
    let mut other = Viewer::default();
    let mut theirs = Game::default();
    let bytes = other.view(PlayerId::new(2), at(0.0), (&[], &registry), HEADER, 0);
    theirs.read(&bytes);
    assert_eq!(theirs.known().entities[&id].body.position()[0], 20.0);
    // A resource moves it: a new generation, and the server's state goes to the driver.
    registry
        .change(id, Take::parts(take::POSITION), |body| {
            body.position = [50.0, 0.0, 0.0];
        })
        .unwrap();
    let moved = viewer.view(ME, at(0.0), (&[], &registry), HEADER, 2);
    let view = game.read(&moved);
    let entry = view.entities[0].1.as_ref().unwrap();
    assert_eq!(entry.body.position()[0], 50.0);
    assert_eq!(entry.generation, generation + 1);
}

/// SplitMix64's step and mixing constants (Steele, Lea and Flood, "Fast splittable
/// pseudorandom number generators", 2014).
const SPLITMIX_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX_MIX_FIRST: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX_MIX_SECOND: u64 = 0x94D0_49BB_1331_11EB;

/// A seeded generator of test values (SplitMix64): the same worlds on every run, no clock.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(SPLITMIX_GAMMA);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(SPLITMIX_MIX_FIRST);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(SPLITMIX_MIX_SECOND);
        mixed ^ (mixed >> 31)
    }

    /// A number in `0..below`.
    fn below(&mut self, below: u64) -> u64 {
        self.next() % below
    }

    /// One time in `one_in`.
    fn one_in(&mut self, one_in: u64) -> bool {
        self.below(one_in) == 0
    }

    /// A coordinate within `reach` whole metres of the origin, either way.
    fn coordinate(&mut self, reach: u64) -> f32 {
        self.below(2 * reach + 1) as f32 - reach as f32
    }
}

#[test]
fn views_encoded_once_are_the_old_encodings_in_random_worlds() {
    use romevi_session::entity::{Detail, ObjectDetail, PedDetail, Role};
    /// The seed of the worlds: any fixed number.
    const SEED: u64 = 0x0003_51E3_0115;
    /// Worlds, and the views made in each.
    const WORLDS: u64 = 24;
    const VIEWS_PER_WORLD: u64 = 30;
    /// Players and entities lie within this many metres of the origin: some in range, some
    /// between the radii, some beyond.
    const REACH: u64 = 320;
    /// The most other players and entities a world has.
    const MOST_OTHERS: u64 = 90;
    const MOST_ENTITIES: u64 = 120;
    /// One in this many others has no pose; one in this many views moves every entity, sits
    /// the viewer down or is confirmed with a number the server no longer has.
    const ONE_IN_WITHOUT_POSE: u64 = 5;
    const ONE_IN_MOVING: u64 = 3;
    const ONE_IN_SEATED: u64 = 6;
    const ONE_IN_LOST: u64 = 8;
    /// A confirmation the server no longer has.
    const LOST_ACK: u32 = 999_999;
    let mut random = Seeded(SEED);
    let kinds = [Kind::Vehicle, Kind::Ped, Kind::Object];
    for _ in 0..WORLDS {
        let mut registry = Registry::default();
        let mut made = Vec::new();
        for _ in 0..random.below(MOST_ENTITIES) {
            let kind = kinds[random.below(kinds.len() as u64) as usize];
            let detail = match kind {
                Kind::Vehicle => Detail::None,
                Kind::Ped => Detail::Ped(PedDetail::default()),
                Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
            };
            let place = [random.coordinate(REACH), random.coordinate(REACH), 0.0];
            let body = Body::at(place, 0.0);
            let origin = Origin::Resource("test".into());
            made.push(
                registry
                    .create_with(kind, 7, &body, origin, detail)
                    .unwrap(),
            );
        }
        let mut viewer = Viewer::default();
        let mut game = Game::default();
        let mut ack = 0;
        for _ in 0..VIEWS_PER_WORLD {
            let others: Vec<(PlayerId, Option<Transform>)> = (0..random.below(MOST_OTHERS))
                .map(|n| {
                    let pose = (!random.one_in(ONE_IN_WITHOUT_POSE)).then(|| {
                        let place = [random.coordinate(REACH), random.coordinate(REACH), 0.0];
                        Transform::new(place, 0.0).unwrap()
                    });
                    (PlayerId::new(n + 2), pose)
                })
                .collect();
            if random.one_in(ONE_IN_MOVING) {
                for id in &made {
                    let shift = random.coordinate(REACH) / REACH as f32;
                    let _ = registry.change(*id, Take::parts(take::POSITION), |body| {
                        body.position[0] += shift;
                    });
                }
            }
            if let Some(id) = made.first().filter(|_| random.one_in(ONE_IN_SEATED)) {
                let now = std::time::Instant::now();
                let _ = registry.sit(ME, *id, -1, None, true, now);
            }
            let at = (!random.one_in(ONE_IN_WITHOUT_POSE)).then(|| {
                let place = [random.coordinate(REACH), random.coordinate(REACH), 0.0];
                Transform::new(place, 0.0).unwrap()
            });
            let confirmed = if random.one_in(ONE_IN_LOST) {
                LOST_ACK
            } else {
                ack
            };
            // `view` makes it with the old encoder too, and compares.
            let bytes = viewer.view(ME, at, (&others, &registry), HEADER, confirmed);
            ack = game.read(&bytes).number;
        }
    }
}

#[test]
fn a_view_carries_a_peds_fall_and_fight_style() {
    use romevi_session::entity::{Detail, PedDetail};
    let detail = PedDetail {
        fall: 3,
        fall_ms: 1500,
        fight_style: 0x5BA3_1D2E,
        ..PedDetail::default()
    };
    let mut registry = Registry::default();
    let body = Body::at([2.0, 0.0, 0.0], 0.0);
    let origin = Origin::Resource("test".into());
    let ped = registry
        .create_with(Kind::Ped, 7, &body, origin, Detail::Ped(detail.clone()))
        .unwrap();
    let mut viewer = Viewer::default();
    let view = Game::default().read(&viewer.view(ME, at(0.0), (&[], &registry), HEADER, 0));
    let (id, shown) = &view.entities[0];
    assert_eq!(*id, ped);
    assert_eq!(shown.as_ref().unwrap().detail.ped(), Some(&detail));
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' parts over a made-up game: a part's slot is its hundreds (part 305 takes slot 3), and
//! the paint slot takes the parts in `PAINTS`.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::vehicle_parts::{FittedReading, PartList, VehicleFitting};

use super::parts::{Bench, Car, FRESH, KEPT, PASSES, Parts, SAY_AGAIN};

const PAINT_SLOT: u32 = 0xFDB5_08CB;
const PAINTS: std::ops::Range<u32> = 100..200;
/// A part that stands for others and never reads as fitted.
const BUNDLE: u32 = 999;
/// A part the game's catalog does not have.
const UNKNOWN: u32 = 5000;
const FRAME: Duration = Duration::from_millis(100);
const DRIVING: f32 = 10.0;

#[derive(Default)]
struct Game {
    parts: BTreeMap<u32, u32>,
    speed: f32,
    occupied: bool,
    siren: bool,
    changes: u32,
    /// Parts that fall off again at once.
    refuses: Vec<u32>,
}

fn slot(part: u32) -> u32 {
    if PAINTS.contains(&part) {
        PAINT_SLOT
    } else {
        part / 100
    }
}

impl Bench for Game {
    type Mark = BTreeMap<u32, u32>;
    fn mark(&mut self, _: u128) -> Option<(Self::Mark, bool)> {
        (!self.parts.is_empty()).then(|| (self.parts.clone(), false))
    }
    fn parts(&mut self, mark: &Self::Mark) -> Option<BTreeMap<u32, u32>> {
        Some(mark.clone())
    }
    fn slot_of(&mut self, part: u32) -> Option<u32> {
        (part != UNKNOWN).then(|| slot(part))
    }
    fn speed_and_empty(&mut self, _: u128) -> Option<(f32, bool)> {
        Some((self.speed, !self.occupied))
    }
    fn set_preset(&mut self, _: u128, preset: u32) {
        self.parts = BTreeMap::from([(slot(preset), preset)]);
    }
    fn fit(&mut self, _: u128, part: u32) {
        self.changes += 1;
        self.siren = false;
        if part != BUNDLE && !self.refuses.contains(&part) {
            self.parts.insert(slot(part), part);
        }
    }
    fn remove(&mut self, _: u128, part: u32) {
        self.changes += 1;
        self.parts.retain(|_, other| *other != part);
    }
    fn siren(&mut self, _: u128) -> bool {
        self.siren
    }
    fn set_siren(&mut self, _: u128, on: bool) {
        self.siren = on;
    }
}

/// One vehicle in one game, its server and a clock.
struct Scene {
    parts: Parts<BTreeMap<u32, u32>>,
    game: Game,
    car: Car,
    now: Instant,
    said: Vec<FittedReading>,
}

impl Scene {
    fn new(on_it: &[u32], simulating: bool) -> Self {
        Self {
            parts: Parts::default(),
            game: Game {
                parts: on_it.iter().map(|part| (slot(*part), *part)).collect(),
                ..Game::default()
            },
            car: Car {
                id: EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap(),
                guid: 7,
                simulating,
            },
            now: Instant::now(),
            said: Vec::new(),
        }
    }

    fn run(&mut self, time: Duration) {
        let end = self.now + time;
        while self.now < end {
            self.now += FRAME;
            let told = self.parts.step(&mut self.game, &[self.car], self.now);
            self.said
                .extend(told.into_iter().map(|packet| match packet {
                    ToServer::Fitted(reading) => reading,
                    other => panic!("not a reading: {other:?}"),
                }));
        }
    }

    fn told(&mut self, revision: u32, fitted: &[u32], on: &[u32], off: &[u32]) {
        let told = VehicleFitting {
            entity: self.car.id.get(),
            revision,
            preset: 0,
            fitted: PartList(fitted.to_vec()),
            on: on.to_vec(),
            off: off.to_vec(),
        };
        self.parts.told(self.car.id, told, self.now);
    }

    /// The server takes what was said last.
    fn taken(&mut self) {
        let last = self.said.last().expect("a reading").clone();
        self.told(last.revision, &last.parts.0, &[], &[]);
    }

    fn has(&self) -> Vec<u32> {
        let mut parts: Vec<u32> = self.game.parts.values().copied().collect();
        parts.sort_unstable();
        parts
    }
}

const A_WHILE: Duration = Duration::from_secs(5);

#[test]
fn the_simulating_game_says_its_cars_parts_until_the_server_has_them() {
    let mut scene = Scene::new(&[110, 305], true);
    scene.run(A_WHILE);
    assert_eq!(scene.said.len(), 1);
    assert_eq!(scene.said[0].parts.0, [110, 305]);
    scene.run(SAY_AGAIN);
    assert_eq!(scene.said.len(), 2, "no answer: said again");
    scene.taken();
    scene.run(SAY_AGAIN * 2);
    assert_eq!(scene.said.len(), 2);
    assert_eq!(scene.game.changes, 0, "its own car is left as it is");
}

#[test]
fn a_repaint_in_a_shop_is_said_once_it_settled() {
    let mut scene = Scene::new(&[110, 305], true);
    scene.run(A_WHILE);
    scene.taken();
    scene.run(A_WHILE);
    scene.game.parts.insert(PAINT_SLOT, 120);
    scene.run(A_WHILE);
    assert_eq!(scene.said.len(), 2);
    assert_eq!(scene.said[1].parts.0, [120, 305]);
}

#[test]
fn another_games_copy_gets_the_list_whole() {
    let mut scene = Scene::new(&[111, 306, 401], false);
    scene.told(0, &[110, 305, 501, UNKNOWN], &[], &[]);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110, 305, 501]);
    assert!(scene.said.is_empty());
}

#[test]
fn on_a_driving_car_paint_goes_on_at_once_and_the_rest_when_it_stands() {
    let mut scene = Scene::new(&[111, 306], false);
    scene.run(FRESH * 2);
    scene.game.speed = DRIVING;
    scene.game.occupied = true;
    scene.told(0, &[110, 305], &[], &[]);
    scene.run(A_WHILE * 4);
    assert_eq!(scene.has(), [110, 306]);
    scene.game.speed = 0.0;
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110, 305], "somebody in it does not matter");
}

#[test]
fn a_copy_just_made_gets_everything_at_once() {
    let mut scene = Scene::new(&[111, 306], false);
    scene.game.speed = DRIVING;
    scene.told(0, &[110, 305], &[], &[]);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110, 305]);
}

#[test]
fn a_resources_change_goes_over_the_list_in_every_game_and_is_read_back() {
    let mut scene = Scene::new(&[110, 305], true);
    scene.run(A_WHILE);
    scene.taken();
    scene.game.siren = true;
    scene.told(1, &[110, 305], &[121, 120], &[305]);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [120], "the later part of a slot counts");
    assert!(scene.game.siren);
    let reading = scene.said.last().unwrap();
    assert_eq!((reading.revision, &reading.parts.0[..]), (1, &[120][..]));

    let mut late = Scene::new(&[111, 306], false);
    late.told(1, &[110, 305], &[121, 120], &[305]);
    late.run(A_WHILE);
    assert_eq!(late.has(), [120]);
}

#[test]
fn a_bundle_and_a_part_that_does_not_fit_are_given_up() {
    let mut scene = Scene::new(&[110], true);
    scene.told(1, &[], &[BUNDLE], &[]);
    scene.run(A_WHILE);
    assert!(scene.game.changes <= PASSES);
    assert_eq!(scene.said.last().unwrap().revision, 1);

    let mut scene = Scene::new(&[110], false);
    scene.game.refuses = vec![305];
    scene.told(0, &[110, 305], &[], &[]);
    scene.run(A_WHILE * 4);
    assert_eq!(scene.game.changes, PASSES);
}

#[test]
fn a_hand_over_keeps_the_servers_list() {
    let mut scene = Scene::new(&[111, 306], false);
    scene.game.refuses = vec![305];
    scene.told(0, &[110, 305], &[], &[]);
    scene.run(A_WHILE);
    scene.car.simulating = true;
    scene.run(SAY_AGAIN);
    assert!(scene.said.is_empty(), "nothing changed here");
    // What it changed and could not tell goes back with the car.
    scene.game.parts.insert(PAINT_SLOT, 130);
    scene.run(FRAME);
    scene.car.simulating = false;
    scene.run(A_WHILE);
    assert!(scene.has().contains(&110));
}

#[test]
fn a_new_copy_starts_over_and_another_version_goes_first() {
    let mut scene = Scene::new(&[111, 306], false);
    let told = VehicleFitting {
        entity: scene.car.id.get(),
        preset: 777,
        fitted: PartList(vec![110, 777]),
        ..VehicleFitting::default()
    };
    scene.parts.told(scene.car.id, told, scene.now);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110, 777]);
    scene.car.guid = 8;
    scene.game.parts = BTreeMap::from([(3, 306)]);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110, 777]);
}

#[test]
fn what_was_told_before_the_vehicle_is_shown_is_kept_for_a_while() {
    let mut scene = Scene::new(&[111], false);
    scene.told(0, &[110], &[], &[]);
    let soon = scene.now + KEPT / 2;
    assert!(scene.parts.step(&mut scene.game, &[], soon).is_empty());
    scene.now = soon;
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [110]);
    let late = scene.now + KEPT * 2;
    scene.parts.step(&mut scene.game, &[], late);
    scene.now = late;
    scene.game.parts.insert(PAINT_SLOT, 140);
    scene.run(A_WHILE);
    assert_eq!(scene.has(), [140], "forgotten with the vehicle");
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bounds of what a game reports of the entities it simulates.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{Body, EntityId, FULL_HEALTH, Kind, PackedBody, Report, Take};

use super::bounds::{Outside, Receipt, Reported, STRIKES};
use super::lost::MAX_LOST_PER_MINUTE;
use super::*;
use crate::world::checks::Check;

const ME: PlayerId = PlayerId::new(1);
/// The time between two reports of these tests.
const EVERY: Duration = Duration::from_millis(50);

/// A car at the origin, whole, that player 1's game simulates.
fn car(registry: &mut Registry) -> EntityId {
    let id = registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("garage".into()),
        )
        .unwrap();
    registry.hand(id, Some(ME));
    id
}

/// One game reporting one entity, sync after sync.
struct Game {
    registry: Registry,
    id: EntityId,
    sequence: u32,
    now: Instant,
    /// Where the game's player is.
    player: Option<[f32; 3]>,
    rules: ReportRules,
}

impl Game {
    fn new(place: Check, repair: Check) -> Self {
        let mut registry = Registry::default();
        let id = car(&mut registry);
        Self {
            registry,
            id,
            sequence: 0,
            now: Instant::now(),
            player: Some([-100.0, 0.0, 0.0]),
            rules: ReportRules { place, repair },
        }
    }

    fn report(&mut self, body: Body) -> Reported {
        self.sequence += 1;
        self.now += EVERY;
        let report = Report {
            id: self.id,
            generation: self.registry.get(self.id).unwrap().generation,
            body: PackedBody::pack(&body).unwrap(),
        };
        let receipt = Receipt {
            now: self.now,
            player: self.player,
            rules: self.rules,
        };
        self.registry
            .report_within((ME, self.sequence), &report, &receipt)
    }

    fn at(&mut self, x: f32) -> Reported {
        self.report(Body::at([x, 0.0, 0.0], 0.0))
    }

    fn health(&mut self, engine: f32, body: f32) -> Reported {
        self.report(Body {
            engine,
            body,
            ..Body::at([0.0; 3], 0.0)
        })
    }

    fn place(&self) -> f32 {
        self.registry.get(self.id).unwrap().position()[0]
    }

    fn engine(&self) -> f32 {
        self.registry
            .get(self.id)
            .unwrap()
            .body
            .unpack()
            .unwrap()
            .engine
    }
}

#[test]
fn a_report_too_far_from_the_last_is_said_and_stored_or_not_as_the_owner_says() {
    for (check, stored) in [
        (Check::Off, 190.0),
        (Check::Log, 190.0),
        (Check::Refuse, 5.0),
    ] {
        let mut game = Game::new(check, Check::Off);
        assert!(game.at(5.0).taken);
        let reported = game.at(190.0);
        assert_eq!(reported.taken, check != Check::Refuse);
        let said = (check != Check::Off).then_some(Outside::Step(185.0));
        assert_eq!(reported.place, said);
        assert_eq!(game.place(), stored);
        assert!(!reported.hand_over);
    }
}

#[test]
fn an_entity_refused_three_times_in_a_row_goes_to_another_game() {
    let mut game = Game::new(Check::Refuse, Check::Off);
    game.at(5.0);
    for _ in 1..STRIKES {
        assert!(!game.at(190.0).hand_over);
    }
    // One within the bounds starts the count again.
    assert!(game.at(6.0).taken);
    for _ in 1..STRIKES {
        assert!(!game.at(190.0).hand_over);
    }
    assert!(game.at(190.0).hand_over);
}

#[test]
fn time_without_reports_earns_an_entity_distance() {
    let mut game = Game::new(Check::Refuse, Check::Off);
    game.at(5.0);
    // A stall of a second and a half in a fast car.
    game.now += Duration::from_millis(1500);
    assert!(game.at(150.0).taken);
    // Reports that travelled unevenly and came together.
    assert!(game.at(170.0).taken);
}

#[test]
fn an_entity_is_reported_near_its_player_and_moves_with_them() {
    let mut game = Game::new(Check::Refuse, Check::Off);
    // The player was just moved away: a sync or two of what they left is not worth a line.
    game.player = Some([5000.0, 0.0, 0.0]);
    for _ in 1..STRIKES {
        let reported = game.at(1.0);
        assert!(!reported.taken && reported.place.is_none() && !reported.hand_over);
    }
    let reported = game.at(1.0);
    assert_eq!(reported.place, Some(Outside::Reach(4999.0)));
    assert!(reported.hand_over);
    // The car they drive is where they are, however far that is from its last place.
    assert!(game.at(4990.0).taken);
}

#[test]
fn the_server_s_own_word_is_what_the_next_report_is_measured_from() {
    let mut game = Game::new(Check::Refuse, Check::Off);
    game.player = None;
    game.at(5.0);
    let moved = |body: &mut Body| body.position = [9000.0, 0.0, 0.0];
    game.registry.change(game.id, Take::ALL, moved).unwrap();
    assert!(game.at(9003.0).taken);
}

#[test]
fn a_place_no_entity_has_is_never_taken() {
    let mut game = Game::new(Check::Off, Check::Off);
    assert!(!game.report(Body::at([0.0, 0.0, -5000.0], 0.0)).taken);
    let mut nowhere = PackedBody::pack(&Body::at([0.0; 3], 0.0)).unwrap();
    nowhere.position[0] = f32::NAN.to_bits();
    let report = Report {
        id: game.id,
        generation: game.registry.get(game.id).unwrap().generation,
        body: nowhere,
    };
    assert!(!game.registry.report(ME, 100, &report));
    assert_eq!(game.place(), 0.0);
}

#[test]
fn a_vehicle_s_health_rises_by_the_server_s_word_alone_when_the_owner_says_so() {
    for (check, kept) in [
        (Check::Off, 900.0),
        (Check::Log, 900.0),
        (Check::Refuse, 400.0),
    ] {
        let mut game = Game::new(Check::Off, check);
        assert_eq!(game.health(400.0, 500.0).repair, None, "damage");
        let raised = game.health(900.0, 500.0);
        assert!(raised.taken, "its motion counts whatever its health says");
        assert_eq!(raised.repair.is_some(), check != Check::Off);
        assert_eq!(game.engine(), kept);
    }
}

#[test]
fn what_the_server_gave_a_vehicle_its_game_may_report() {
    let mut game = Game::new(Check::Off, Check::Refuse);
    game.health(400.0, 400.0);
    let repaired = |body: &mut Body| (body.engine, body.body) = (FULL_HEALTH, FULL_HEALTH);
    // Without a new generation: the simulating game is told apart, and first still has less.
    game.registry.decide_body(game.id, repaired).unwrap();
    assert_eq!(game.health(400.0, 400.0).repair, None);
    assert_eq!(game.health(FULL_HEALTH, FULL_HEALTH).repair, None);
    assert_eq!(game.engine(), FULL_HEALTH);
    // Once reached it is used up.
    game.health(300.0, 400.0);
    assert!(game.health(FULL_HEALTH, 400.0).repair.is_some());
    assert_eq!(game.engine(), 300.0);
    game.registry.change(game.id, Take::ALL, repaired).unwrap();
    assert_eq!(game.health(FULL_HEALTH, FULL_HEALTH).repair, None);
    assert_eq!(game.engine(), FULL_HEALTH);
}

#[test]
fn a_game_loses_so_many_entities_in_a_minute() {
    let start = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry);
    for _ in 0..MAX_LOST_PER_MINUTE {
        assert!(registry.may_lose(ME, id, start));
    }
    assert!(!registry.may_lose(ME, id, start));
    // What it does not simulate counts for nobody.
    assert!(registry.may_lose(PlayerId::new(2), id, start));
    assert!(registry.may_lose(ME, id, start + Duration::from_secs(60)));
}

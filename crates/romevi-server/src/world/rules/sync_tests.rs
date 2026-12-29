// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game's sync may say, under the owner's rules, and what a game that sends no pose sees.
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, EntityId, Kind, PackedBody, Report};
use romevi_session::state::{Packed, Sync};
use romevi_session::{Combat, DRIVER, Motion, Player, PlayerId, Transform};

use crate::world::checks::Check;
use crate::world::entities::bounds::STRIKES;
use crate::world::entities::lost::MAX_LOST_PER_MINUTE;
use crate::world::entities::{Lifetimes, MAINTAIN_EVERY, Origin, ReportRules};
use crate::world::fights::HealthRules;
use crate::world::roster::{Requester, Seat};
use crate::world::rules::vehicles::repair_service::StationRepair;
use crate::world::sight::Settings;
use crate::world::sync::{SyncRules, Synced};
use crate::world::views::Viewer;
use crate::world::{Moment, World};

const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// Every rule refuses.
const STRICT: SyncRules = SyncRules {
    entities: ReportRules {
        place: Check::Refuse,
        repair: Check::Refuse,
    },
    silence: Check::Refuse,
    health: HealthRules {
        check: Check::Refuse,
        most: 200,
        regen: 5.0,
    },
    stations: StationRepair {
        stations: false,
        service: false,
    },
};

/// Player 1 at the origin and player 2 beside them, both in the world.
fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, x) in [(1, 0.0), (2, 30.0)] {
        let id = PlayerId::new(id);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(at(x)),
                }),
            },
        );
        let mut seat = Seat::new((), id.get(), now);
        seat.loaded = Some(world.world_epoch);
        seat.heard = Some(now);
        seat.motion.authorize_teleport(at(x), now);
        world.seats.insert(id, seat);
        // As the game's own sync does: others look players up by where they are.
        world.player_grid.file(id, Some(at(x).position()));
    }
    world
}

fn at(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

fn sync(sequence: u32, pose: Option<Transform>, reports: Vec<Report>) -> Sync {
    Sync {
        epoch: 0,
        sequence,
        ack: 0,
        base: 0,
        sample: pose.map(Packed::pack),
        reports,
    }
}

fn take(world: &mut World<()>, sync: &Sync, now: Instant, rules: SyncRules) -> Synced {
    let moment = Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    };
    world
        .take_sync(PlayerId::new(1), sync, moment, rules, Lifetimes::default)
        .unwrap()
}

fn car(world: &mut World<()>) -> EntityId {
    let me = PlayerId::new(1);
    let body = Body::at([5.0, 0.0, 0.0], 0.0);
    let car = world
        .entities
        .create(Kind::Vehicle, MODEL, &body, Origin::Player(me))
        .unwrap();
    world.entities.hand(car, Some(me));
    car
}

#[test]
fn an_entity_reported_out_of_bounds_three_times_leaves_its_game() {
    let start = Instant::now();
    let mut world = world(start);
    let car = car(&mut world);
    let me = Some(PlayerId::new(1));
    let mut sequence = 1;
    // Just before the upkeep's next round, which would hand it over by its own rules.
    world.maintain_entities(start, false, Lifetimes::default);
    let mut report = |world: &mut World<()>, x: f32| {
        sequence += 1;
        let now = start + Duration::from_millis(u64::from(sequence) * 40);
        let report = Report {
            id: car,
            generation: world.entities.get(car).unwrap().generation,
            body: PackedBody::pack(&Body::at([x, 0.0, 0.0], 0.0)).unwrap(),
        };
        take(
            world,
            &sync(sequence, Some(at(0.0)), vec![report]),
            now,
            STRICT,
        )
    };
    assert!(report(&mut world, 6.0).decisions.findings.is_empty());
    let first = report(&mut world, 200.0);
    assert_eq!(first.decisions.findings.len(), 1);
    assert!(first.decisions.findings[0].refused);
    for _ in 2..STRIKES {
        report(&mut world, 200.0);
    }
    assert_eq!(world.entities.get(car).unwrap().simulator, me);
    let last = report(&mut world, 200.0);
    let kept = world.entities.get(car).unwrap();
    assert_eq!(kept.simulator, None);
    assert_eq!(kept.position(), [6.0, 0.0, 0.0]);
    assert!(
        !last.decisions.resources.is_empty(),
        "the hand-over is told"
    );
}

#[test]
fn a_player_on_foot_far_away_after_a_silence_is_shown_where_they_were() {
    let start = Instant::now();
    let later = start + Duration::from_secs(3);
    for (check, x) in [
        (Check::Off, 400.0),
        (Check::Log, 400.0),
        (Check::Refuse, 0.0),
    ] {
        let mut world = world(start);
        let rules = SyncRules {
            silence: check,
            ..STRICT
        };
        let synced = take(
            &mut world,
            &sync(2, Some(at(400.0)), Vec::new()),
            later,
            rules,
        );
        assert_eq!(
            synced.decisions.findings.len(),
            usize::from(check != Check::Off)
        );
        let pose = world.pose(PlayerId::new(1)).unwrap();
        assert_eq!(pose.position()[0], x);
    }
}

#[test]
fn a_game_that_sends_no_pose_sees_nobody_and_is_seen_by_nobody() {
    let now = Instant::now();
    let mut world = world(now);
    car(&mut world);
    let mut viewer = Viewer::default();
    let settings = Settings::default();
    let mut seen = take(&mut world, &sync(2, Some(at(0.0)), Vec::new()), now, STRICT).view;
    assert!(!seen.candidates.is_empty());
    seen.view(&mut viewer, &settings, 0);
    assert_eq!(viewer.shown().len(), 1);
    let mut blind = take(&mut world, &sync(3, None, Vec::new()), now, STRICT).view;
    assert!(blind.at.is_none() && blind.candidates.is_empty());
    blind.view(&mut viewer, &settings, 0);
    assert!(viewer.shown().is_empty());
    let presences = world.presences(now, false);
    assert_eq!(presences[0].position, None);
}

#[test]
fn past_the_minute_s_number_a_lost_entity_stays_with_its_game_when_refused() {
    let now = Instant::now();
    let me = PlayerId::new(1);
    let member = Requester {
        id: me,
        connection: 1,
    };
    let mut world = world(now);
    let car = car(&mut world);
    for _ in 0..MAX_LOST_PER_MINUTE {
        world.entities.hand(car, Some(me));
        let lost = world.lost_entity(&member, car.get(), now, Check::Refuse);
        assert!(lost.unwrap().findings.is_empty());
        assert_eq!(world.entities.get(car).unwrap().simulator, None);
    }
    world.entities.hand(car, Some(me));
    let refused = world
        .lost_entity(&member, car.get(), now, Check::Refuse)
        .unwrap();
    assert_eq!(refused.findings.len(), 1);
    assert_eq!(world.entities.get(car).unwrap().simulator, Some(me));
    let logged = world.lost_entity(&member, car.get(), now, Check::Log);
    assert!(logged.is_ok());
    assert_eq!(world.entities.get(car).unwrap().simulator, None);
}

#[test]
fn a_health_above_the_owner_s_limit_is_held_to_it_when_refused() {
    let now = Instant::now();
    let combat = |health, max_health| Combat {
        weapon: 0,
        health,
        max_health,
        aim: None,
    };
    let strong = at(0.0).with_combat(Some(combat(5000, 5000))).unwrap();
    for (check, kept) in [
        (Check::Off, (5000.0, 5000.0)),
        (Check::Log, (5000.0, 5000.0)),
        (Check::Refuse, (200.0, 200.0)),
    ] {
        let mut world = world(now);
        let mut rules = STRICT;
        rules.health.check = check;
        let synced = take(&mut world, &sync(2, Some(strong), Vec::new()), now, rules);
        let said = usize::from(check != Check::Off);
        assert_eq!(synced.decisions.findings.len(), said);
        let seat = &world.seats[&PlayerId::new(1)];
        assert_eq!(seat.standing.health(), kept);
    }
}

#[test]
fn a_server_that_stood_still_puts_nobody_out_of_their_seat() {
    let start = Instant::now();
    let mut world = world(start);
    let car = car(&mut world);
    let driver = PlayerId::new(2);
    world
        .entities
        .sit(driver, car, DRIVER, None, true, start)
        .unwrap();
    world.maintain_entities(start, false, Lifetimes::default);
    let driving = |world: &World<()>| {
        let entity = world.entities.get(car).unwrap();
        (entity.player_driver(), entity.simulator)
    };
    // Half a minute's stall: player 1's sync is the first read after it.
    let after = start + Duration::from_secs(30);
    world.seats.get_mut(&PlayerId::new(1)).unwrap().heard = Some(after);
    world.maintain_entities(after, false, Lifetimes::default);
    assert_eq!(driving(&world), (Some(driver), Some(driver)));
    // Player 2 says nothing though rounds go on: out, as always.
    for tenth in 1..=25u32 {
        let now = after + MAINTAIN_EVERY * tenth;
        world.maintain_entities(now, false, Lifetimes::default);
    }
    assert_eq!(driving(&world).0, None);
}

#[test]
fn a_sync_walks_no_table_of_looks_or_sits_unless_something_went() {
    let start = Instant::now();
    let mut world = world(start);
    let car = car(&mut world);
    let look = romevi_session::VehicleLook::new(7, vec![11]);
    world.set_vehicle_look(car, look).unwrap();
    let mut sequence = 1;
    let mut again = |world: &mut World<()>| {
        sequence += 1;
        let now = start + Duration::from_millis(u64::from(sequence));
        let sync = sync(sequence, Some(at(0.0)), Vec::new());
        take(world, &sync, now, STRICT).decisions
    };
    again(&mut world);
    let walked = world.forgotten.walks;
    for _ in 0..10 {
        assert!(again(&mut world).everyone.is_empty());
    }
    assert_eq!(
        world.forgotten.walks, walked,
        "nothing went, nothing walked"
    );
    assert!(world.vehicle_looks.get(car).is_some());
    // The car goes: the next sync forgets its look and tells every game, once.
    world.entities.remove(car);
    assert_eq!(again(&mut world).everyone.len(), 1);
    assert!(world.vehicle_looks.get(car).is_none());
    assert_eq!(world.forgotten.walks, walked + 1);
    assert!(again(&mut world).everyone.is_empty());
    assert_eq!(world.forgotten.walks, walked + 1);
}

#[test]
fn how_fast_someone_went_is_judged_by_when_their_syncs_came() {
    let start = Instant::now();
    let mut world = world(start);
    let mut take_late = |sequence: u32, x: f32, came: Duration, taken: Duration| {
        let moment = Moment {
            now: start + taken,
            clock: 10_000,
            requires_spawn: false,
        };
        let sync = sync(sequence, Some(at(x)), Vec::new());
        let me = PlayerId::new(1);
        world
            .apply_sync(
                me,
                (&sync, start + came),
                moment,
                STRICT,
                Lifetimes::default,
            )
            .unwrap();
        world.pose(me).unwrap().position()[0]
    };
    let ms = Duration::from_millis;
    assert_eq!(take_late(2, 1.0, ms(50), ms(50)), 1.0);
    // Two that came two seconds apart, though the server got to both at once: what is far for a
    // moment is a legal way for two seconds.
    assert_eq!(take_late(3, 1.5, ms(100), ms(2100)), 1.5);
    assert_eq!(take_late(4, 150.0, ms(2100), ms(2100)), 150.0);
    // And waiting in the server buys nobody a longer way: 100 m in 50 ms stay refused.
    assert_eq!(take_late(5, 250.0, ms(2150), ms(9000)), 150.0);
}

#[test]
fn a_health_rise_at_an_open_gas_station_is_not_said_as_a_game_s_own_repair() {
    use crate::world::vehicles::stations::A_STATION;
    let start = Instant::now();
    let station = Transform::new(A_STATION, 0.0).unwrap();
    let findings = |stations: StationRepair, standing: Transform| {
        let mut world = world(start);
        let me = PlayerId::new(1);
        let seat = world.seats.get_mut(&me).unwrap();
        seat.motion.authorize_teleport(standing, start);
        let player = world.players.get_mut(&me).unwrap();
        player.motion.as_mut().unwrap().transform = Some(standing);
        let car = car(&mut world);
        let parked = world.entities.decide_body(car, |body| {
            body.position = standing.position();
            body.engine = 200.0;
        });
        parked.unwrap();
        let mended = Body {
            engine: 1000.0,
            ..Body::at(standing.position(), 0.0)
        };
        let report = Report {
            id: car,
            generation: world.entities.get(car).unwrap().generation,
            body: PackedBody::pack(&mended).unwrap(),
        };
        let rules = SyncRules {
            entities: ReportRules {
                place: Check::Off,
                repair: Check::Log,
            },
            silence: Check::Off,
            stations,
            ..STRICT
        };
        let now = start + Duration::from_millis(100);
        let synced = take(
            &mut world,
            &sync(2, Some(standing), vec![report]),
            now,
            rules,
        );
        synced.decisions.findings.len()
    };
    let open = StationRepair {
        stations: true,
        service: true,
    };
    assert_eq!(findings(open, station), 0, "the station's repair");
    assert_eq!(findings(STRICT.stations, station), 1, "the service is off");
    assert_eq!(findings(open, at(0.0)), 1, "no station there");
}

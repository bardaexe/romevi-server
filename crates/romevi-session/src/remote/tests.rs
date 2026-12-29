// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::curve::body_at;
use super::*;
use crate::Action;
use crate::entity::Body;

fn at(x: f32, heading: f32, vx: f32) -> Option<Transform> {
    Transform::new([x, 0.0, 0.0], heading)
        .unwrap()
        .with_action(Action {
            velocity: [vx, 0.0, 0.0],
            ..Action::default()
        })
        .ok()
}

#[test]
fn players_move_smoothly_between_views_and_stop_after_a_while() {
    let id = PlayerId::new(2);
    let mut remotes = Remotes::default();
    // Views every 50 ms of the server's clock, arriving 30 ms after they were made.
    for n in 0..4u32 {
        let time = 1000 + n * 50;
        remotes.receive(
            time,
            f64::from(time) - 970.0,
            &[(id, at(n as f32, 0.0, 20.0))],
            &[],
        );
    }
    // This game's 210 ms is the server's 1180: drawn at 1120, between x 2 and 3.
    let poses = remotes.poses(210.0);
    assert_eq!(poses.len(), 1);
    assert!((poses[0].1.position()[0] - 2.4).abs() < 1e-3);
    assert_eq!(remotes.shown_at_of(id, 210.0), Some(1120));
    assert_eq!(remotes.shown_at(210.0), Some(1120));
    // Long after the last view: carried on from 20 m/s to a stand over 250 ms.
    let later = remotes.poses(1000.0)[0].1.position()[0];
    assert!((later - (3.0 + 2.5)).abs() < 1e-3, "{later}");
}

#[test]
fn headings_turn_the_short_way_and_players_out_of_range_go() {
    let (a, b) = (PlayerId::new(2), PlayerId::new(3));
    let mut remotes = Remotes::default();
    remotes.receive(
        0,
        0.0,
        &[(a, at(0.0, 3.0, 0.0)), (b, at(5.0, 0.0, 0.0))],
        &[],
    );
    remotes.receive(50, 50.0, &[(a, at(0.0, -3.0, 0.0)), (b, None)], &[]);
    let poses = remotes.poses(85.0);
    assert_eq!(poses.len(), 1, "b has no pose any more");
    // Half way from 3.0 to -3.0 the short way is past π, not 0.
    let heading = poses[0].1.heading();
    assert!(heading.abs() > 3.1, "{heading}");
    remotes.receive(150, 150.0, &[], &[]);
    assert!(remotes.poses(200.0).is_empty());
}

#[test]
fn a_late_view_adds_history_without_bringing_anyone_back() {
    let (a, b) = (PlayerId::new(2), PlayerId::new(3));
    let mut remotes = Remotes::default();
    remotes.receive(u32::MAX - 29, 0.0, &[(a, at(0.0, 0.0, 0.0))], &[]);
    // The server's clock wraps: 30 ms later is 0.
    remotes.receive(30, 60.0, &[(a, at(2.0, 0.0, 0.0))], &[]);
    remotes.receive(
        0,
        61.0,
        &[(a, at(1.0, 0.0, 0.0)), (b, at(9.0, 0.0, 0.0))],
        &[],
    );
    // Drawn 30 ms after the first view: the late one's sample.
    let poses = remotes.poses(90.0);
    assert_eq!(poses.len(), 1);
    assert!((poses[0].1.position()[0] - 1.0).abs() < 1e-4);
}

#[test]
fn a_player_s_newest_sample_has_an_age() {
    let (a, b) = (PlayerId::new(2), PlayerId::new(3));
    let mut remotes = Remotes::default();
    assert_eq!(remotes.age(a, 0.0), None);
    // A view made at the server's 1000 ms arrives at this game's 30 ms.
    remotes.receive(1000, 30.0, &[(a, at(0.0, 0.0, 0.0))], &[]);
    assert_eq!(remotes.age(a, 30.0), Some(0.0));
    // No new view: 400 ms on, the sample is 400 ms old.
    assert_eq!(remotes.age(a, 430.0), Some(400.0));
    assert_eq!(remotes.age(b, 430.0), None, "b was never listed");
}

#[test]
fn entities_glide_between_views_and_decisions_apply_at_once() {
    use crate::entity::{ENTITY_BASE, Kind};
    let id = EntityId::new(u64::from(ENTITY_BASE)).unwrap();
    let car = |x: f32, simulator: Option<u64>, generation: u32| Shared {
        id,
        kind: Kind::Vehicle,
        model: 7,
        body: Body {
            velocity: [20.0, 0.0, 0.0],
            ..Body::at([x, 0.0, 0.0], 0.0)
        },
        simulator: simulator.map(PlayerId::new),
        generation,
        take: crate::entity::Take::ALL,
        seats: vec![],
        street: false,
        event: false,
        detail: crate::entity::Detail::None,
    };
    let mut remotes = Remotes::default();
    for n in 0..4u32 {
        let time = 1000 + n * 50;
        let simulator = (n == 3).then_some(2);
        remotes.receive(
            time,
            f64::from(time) - 970.0,
            &[],
            &[car(n as f32, simulator, 1)],
        );
    }
    let shown = remotes.entities(130.0, None);
    assert_eq!(shown.len(), 1);
    // A vehicle is drawn 10 ms behind at first, between the second and third views...
    assert!((shown[0].body.position[0] - 1.8).abs() < 1e-4);
    // ...but who simulates it is the newest view's.
    assert_eq!(shown[0].simulator, Some(PlayerId::new(2)));
    // A new generation that put it elsewhere is not blended into.
    remotes.receive(1200, 230.0, &[], &[car(500.0, Some(2), 2)]);
    assert!((remotes.entities(240.0, None)[0].body.position[0] - 500.0).abs() < 1e-3);
    // Gone from the view: gone.
    remotes.receive(1250, 280.0, &[], &[]);
    assert!(remotes.entities(380.0, None).is_empty());
}

#[test]
fn a_repeated_sample_is_no_sample_and_a_player_setting_off_starts_from_where_they_stood() {
    let id = PlayerId::new(2);
    let mut remotes = Remotes::default();
    // Running east at 5 m/s; the view at 100 repeats the sample of 50 (a late sender).
    let places = [0.0, 0.25, 0.25, 0.75, 1.0];
    for (n, x) in places.iter().enumerate() {
        let time = n as u32 * 50;
        remotes.receive(time, f64::from(time), &[(id, at(*x, 0.0, 5.0))], &[]);
    }
    // Drawn at 140 (60 behind the newest 200): nine tenths from 0.25 to 0.75, not stopped.
    let drawn = remotes.poses(200.0)[0].1.position()[0];
    assert!((drawn - 0.7).abs() < 0.02, "{drawn}");
    // Standing from 0 to 500, then off at 5 m/s: drawn at 525 it is 12.5 cm on, not blended
    // over the whole time it stood.
    let mut remotes = Remotes::default();
    for n in 0..=10u32 {
        remotes.receive(n * 50, f64::from(n * 50), &[(id, at(0.0, 0.0, 0.0))], &[]);
    }
    remotes.receive(550, 550.0, &[(id, at(0.25, 0.0, 5.0))], &[]);
    let set_off = remotes.poses(585.0)[0].1.position()[0];
    assert!((set_off - 0.125).abs() < 1e-3, "{set_off}");
    // Heard at every view, changed or not.
    assert_eq!(remotes.age(id, 550.0), Some(0.0));
}

#[test]
fn a_player_whose_samples_stall_is_drawn_later_than_one_on_a_good_line() {
    let (steady, stalling) = (PlayerId::new(2), PlayerId::new(3));
    let mut remotes = Remotes::default();
    let mut last = 0.0;
    // Views every 50 ms, each 30 ms on the way. The stalling player's game is late twice in
    // every six views (the views repeat their sample), then catches up.
    for n in 0..80u32 {
        let time = 1000 + n * 50;
        let truth = n as f32 * 0.25;
        if !matches!(n % 6, 3 | 4) {
            last = truth;
        }
        remotes.receive(
            time,
            f64::from(time) - 970.0,
            &[
                (steady, at(truth, 0.0, 5.0)),
                (stalling, at(last, 0.0, 5.0)),
            ],
            &[],
        );
    }
    let now = 79.0 * 50.0 + 30.0;
    assert_eq!(remotes.delay_of(steady, now), Some(60.0));
    // A 150 ms gap half the time: the interval, 100 ms more, and the margin.
    let delay = remotes.delay_of(stalling, now).unwrap();
    assert!((delay - 160.0).abs() < 1e-6, "{delay}");
    // A shot at them names the moment they are drawn at, 100 ms before the steady one's.
    let (shown, shown_late) = (
        remotes.shown_at_of(steady, now).unwrap(),
        remotes.shown_at_of(stalling, now).unwrap(),
    );
    assert_eq!(remotes.shown_at(now), Some(shown - 50), "between them");
    assert_eq!(shown.wrapping_sub(shown_late), 100);
    assert_eq!(remotes.shown_at_of(PlayerId::new(9), now), None);
}

#[test]
fn a_late_sample_is_gone_over_to_and_only_a_teleport_is_a_jump() {
    let id = PlayerId::new(2);
    let mut remotes = Remotes::default();
    let see = |remotes: &mut Remotes, time: u32, x: f32, speed: f32| {
        remotes.receive(time, f64::from(time), &[(id, at(x, 0.0, speed))], &[]);
    };
    let x = |remotes: &Remotes, local: f64| remotes.poses(local)[0].1.position()[0];
    // Running at 7 m/s, then nothing for 200 ms: carried on meanwhile.
    for n in 0..=20u32 {
        see(&mut remotes, n * 50, n as f32 * 0.35, 7.0);
    }
    let carried = x(&remotes, 1199.0);
    assert!(carried > 7.0, "{carried}");
    // They had stopped: what is drawn goes back to them without a jump.
    see(&mut remotes, 1200, 7.1, 0.0);
    let mut last = carried;
    for ms in 1200..2000 {
        let now = x(&remotes, f64::from(ms));
        assert!((now - last).abs() < 0.02, "{last} to {now} at {ms}");
        last = now;
    }
    assert!((last - 7.1).abs() < 0.01, "{last}");
    // Put 300 m away: there at once, and nothing in between.
    see(&mut remotes, 2000, 300.0, 0.0);
    assert_eq!(x(&remotes, 2000.0), 300.0);
}

#[test]
fn a_car_that_turns_across_south_turns_the_short_way() {
    use crate::entity::{ENTITY_BASE, Kind};
    let id = EntityId::new(u64::from(ENTITY_BASE)).unwrap();
    let mut remotes = Remotes::default();
    for (time, heading) in [(0u32, 178.0), (100, -178.0)] {
        let car = Shared {
            id,
            kind: Kind::Vehicle,
            model: 7,
            body: Body::at([0.0; 3], heading),
            simulator: None,
            generation: 1,
            take: crate::entity::Take::ALL,
            seats: vec![],
            street: false,
            event: false,
            detail: crate::entity::Detail::None,
        };
        remotes.receive(time, f64::from(time), &[], &[car]);
    }
    let heading = remotes.entities(60.0, None)[0].body.heading();
    assert!((heading.abs() - 180.0).abs() < 0.01, "{heading}");
}

#[test]
fn an_entity_put_somewhere_else_is_not_drawn_on_the_way_there() {
    let body = |x: f32, speed: f32| Body {
        velocity: [speed, 0.0, 0.0],
        ..Body::at([x, 0.0, 0.0], 0.0)
    };
    // Sixty metres in a tenth of a second at ten metres a second: put there.
    let put = VecDeque::from([(0.0, body(0.0, 10.0)), (100.0, body(60.0, 10.0))]);
    assert_eq!(body_at(&put, 90.0, false).unwrap().position[0], 0.0);
    assert_eq!(body_at(&put, 100.0, false).unwrap().position[0], 60.0);
    // The same way at its own speed is drawn in between, and so is a shove from a standstill.
    let fast = VecDeque::from([(0.0, body(0.0, 80.0)), (500.0, body(40.0, 80.0))]);
    assert!((body_at(&fast, 250.0, false).unwrap().position[0] - 20.0).abs() < 1.0);
    let shoved = VecDeque::from([(0.0, body(0.0, 0.0)), (100.0, body(6.0, 0.0))]);
    assert!((body_at(&shoved, 50.0, false).unwrap().position[0] - 3.0).abs() < 0.5);
}

#[test]
fn an_entity_whose_updates_stopped_stands_without_a_speed() {
    let bodies = VecDeque::from([(
        0.0,
        Body {
            velocity: [1.4, 0.0, 0.0],
            ..Body::at([0.0; 3], 0.0)
        },
    )]);
    let carried = body_at(&bodies, 200.0, false).unwrap();
    assert_eq!(carried.velocity, [1.4, 0.0, 0.0]);
    let still = body_at(&bodies, 600.0, false).unwrap();
    assert_eq!(still.velocity, [0.0; 3]);
    assert!((still.position[0] - 0.35).abs() < 1e-6);
}

#[test]
fn a_driver_whose_updates_stopped_has_a_car_without_a_speed() {
    let ride = crate::Ride {
        model: 7,
        seat: crate::DRIVER,
        position: [0.0; 3],
        rotation: [0.0; 3],
        velocity: [20.0, 0.0, 0.0],
    };
    let driving = at(0.0, 0.0, 20.0).unwrap().with_ride(Some(ride)).unwrap();
    let samples = VecDeque::from([(0.0, driving)]);
    let still = pose_at(&samples, 600.0).unwrap();
    assert_eq!(still.ride().unwrap().velocity, [0.0; 3]);
    assert_eq!(still.action().velocity, [0.0; 3]);
}

#[test]
fn the_server_s_clock_now_is_the_newest_view_s_carried_on() {
    let mut remotes = Remotes::default();
    assert_eq!(remotes.server_now(0.0), None, "no view yet");
    // A view made at the server's 1000 ms arrives at this game's 30 ms.
    remotes.receive(1000, 30.0, &[], &[]);
    assert_eq!(remotes.server_now(30.0), Some(1000));
    assert_eq!(remotes.server_now(530.0), Some(1500));
    // A later, slower view does not move the clock back.
    remotes.receive(1100, 160.0, &[], &[]);
    assert_eq!(remotes.server_now(530.0), Some(1500));
    // The server's clock wraps, and so does this.
    let mut wrapping = Remotes::default();
    wrapping.receive(u32::MAX - 9, 0.0, &[], &[]);
    assert_eq!(wrapping.server_now(20.0), Some(10));
}

#[test]
fn what_this_game_simulates_has_the_server_s_change_together_with_its_order() {
    use crate::entity::{ENTITY_BASE, Kind};
    let (me, other) = (PlayerId::new(1), PlayerId::new(2));
    let id = EntityId::new(u64::from(ENTITY_BASE)).unwrap();
    let ped = |x: f32, engine: f32, generation: u32| Shared {
        id,
        kind: Kind::Ped,
        model: 7,
        body: Body {
            engine,
            ..Body::at([x, 0.0, 0.0], 0.0)
        },
        simulator: Some(me),
        generation,
        take: crate::entity::Take::ALL,
        seats: vec![],
        street: false,
        event: false,
        detail: crate::entity::Detail::None,
    };
    let mut remotes = Remotes::default();
    for n in 0..4u32 {
        let time = 1000 + n * 50;
        remotes.receive(time, f64::from(time) - 970.0, &[], &[ped(3.0, 0.0, 1)]);
    }
    // A script moves it by a few metres and gives it a health.
    remotes.receive(1200, 230.0, &[], &[ped(8.0, 120.0, 2)]);
    let own = &remotes.entities(231.0, Some(me))[0];
    assert_eq!((own.generation, own.body.position[0]), (2, 8.0));
    assert_eq!(own.body.engine, 120.0);
    // Another game draws it from its views, a little late.
    let drawn = &remotes.entities(231.0, Some(other))[0];
    assert_eq!((drawn.generation, drawn.body.position[0]), (2, 3.0));
}

/// A driver at `x`, their car doing `speed` along x.
fn driving(x: f32, speed: f32) -> Transform {
    let ride = crate::Ride {
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [speed, 0.0, 0.0],
        model: 1,
        seat: crate::DRIVER,
    };
    let velocity = [speed, 0.0, 0.0];
    let action = Action {
        velocity,
        ..Action::default()
    };
    let pose = Transform::new([x, 0.0, 0.0], 0.0).unwrap();
    let pose = pose.with_action(action).unwrap();
    pose.with_ride(Some(ride)).unwrap()
}

#[test]
fn a_car_put_somewhere_else_with_its_driver_is_there_at_once_and_a_fast_one_drives() {
    let me = PlayerId::new(9);
    let place = |remotes: &Remotes, local: f64| {
        let (_, pose) = remotes.poses(local)[0];
        pose.ride().unwrap().position[0]
    };
    // 60 m/s, a view every 50 ms: 3 m each, drawn in between.
    let mut remotes = Remotes::default();
    for n in 0..10u32 {
        let x = n as f32 * 3.0;
        let at = n * 50;
        remotes.receive(at, f64::from(at), &[(me, Some(driving(x, 60.0)))], &[]);
    }
    let driven = place(&remotes, 450.0);
    assert!(driven > 15.0 && driven < 27.0, "{driven}");
    // Put 300 m on: there with the view that says so, never on the way.
    remotes.receive(500, 500.0, &[(me, Some(driving(327.0, 0.0)))], &[]);
    for local in [500.0, 520.0, 550.0, 600.0] {
        assert_eq!(place(&remotes, local), 327.0, "{local}");
    }
}

/// Car `x` along its way at 28 m/s, simulated by player `simulator`.
fn fast_car(x: f32, simulator: u64, generation: u32) -> Shared {
    Shared {
        id: EntityId::new(u64::from(crate::entity::ENTITY_BASE)).unwrap(),
        kind: crate::entity::Kind::Vehicle,
        model: 7,
        body: Body {
            velocity: [28.0, 0.0, 0.0],
            engine: 900.0,
            ..Body::at([x, 0.0, 0.0], 0.0)
        },
        simulator: Some(PlayerId::new(simulator)),
        generation,
        take: crate::entity::Take::ALL,
        seats: vec![],
        street: false,
        event: false,
        detail: crate::entity::Detail::None,
    }
}

/// A car that player 2 drives at 28 m/s, a view every 50 ms until 350 ms; player 1's game shows it.
fn shown_fast_car() -> Remotes {
    let mut remotes = Remotes::default();
    for n in 0..8u32 {
        let at = n * 50;
        remotes.receive(at, f64::from(at), &[], &[fast_car(n as f32 * 1.4, 2, 1)]);
    }
    remotes
}

fn mine(remotes: &Remotes, local: f64) -> Body {
    remotes.entities(local, Some(PlayerId::new(1)))[0].body
}

#[test]
fn a_fast_car_given_to_this_game_goes_on_from_where_it_was_drawn() {
    let mut remotes = shown_fast_car();
    let drawn = mine(&remotes, 400.0).position[0];
    remotes.receive(400, 400.0, &[], &[fast_car(11.2, 1, 2)]);
    let taken = mine(&remotes, 400.0).position[0];
    assert!((taken - drawn).abs() < 0.1, "{drawn} to {taken}");
    // A script moves it by 5 m while it is this game's: there at once.
    remotes.receive(450, 450.0, &[], &[fast_car(17.6, 1, 3)]);
    assert_eq!(mine(&remotes, 450.0).position[0], 17.6);
}

#[test]
fn a_script_s_change_that_comes_with_the_hand_over_is_taken_up() {
    // A health: the place is the drawn one, the health the script's.
    let mut remotes = shown_fast_car();
    let drawn = mine(&remotes, 400.0).position[0];
    let mut hurt = fast_car(11.2, 1, 2);
    hurt.body.engine = 300.0;
    remotes.receive(400, 400.0, &[], &[hurt]);
    let taken = mine(&remotes, 400.0);
    assert_eq!(taken.engine, 300.0);
    assert!((taken.position[0] - drawn).abs() < 0.1);
    // A move by 5 m: its speed does not explain that gap.
    let mut remotes = shown_fast_car();
    remotes.receive(400, 400.0, &[], &[fast_car(16.2, 1, 2)]);
    assert_eq!(mine(&remotes, 400.0).position[0], 16.2);
    // Of something that stands, a move by half a metre.
    let still = |x: f32, simulator: u64, generation: u32| {
        let mut car = fast_car(x, simulator, generation);
        car.body.velocity = [0.0; 3];
        car
    };
    let mut remotes = Remotes::default();
    for n in 0..8u32 {
        remotes.receive(n * 50, f64::from(n * 50), &[], &[still(3.0, 2, 1)]);
    }
    remotes.receive(400, 400.0, &[], &[still(3.5, 1, 2)]);
    assert_eq!(mine(&remotes, 400.0).position[0], 3.5);
}

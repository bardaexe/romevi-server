// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sight's rules in the world: a box keeps a player out of another's view, the marks overrule
//! it, a resource's boxes and marks go with it, and an explosion does not hurt a player a box
//! shields.
use std::time::Instant;

use romevi_script::Blast;
use romevi_session::{Motion, Player, PlayerId, Transform};

use crate::world::roster::Seat;
use crate::world::rules::blasts::Timing;
use crate::world::sight::{HitCover, Occluder, Settings, Subject};
use crate::world::views::Viewer;
use crate::world::{Moment, World};

/// Far enough apart that `visibility_near` does not show them.
const APART: f32 = 30.0;

fn world(players: &[(u64, [f32; 3])], now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, at) in players {
        let id = PlayerId::new(*id);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new(*at, 0.0).unwrap()),
                }),
            },
        );
        let mut seat = Seat::new((), id.get() + 100, now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
        world.file_player(id);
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

/// A wall across the x axis at `x`, wide and tall enough that nothing sees round it.
fn wall(x: f32) -> Occluder {
    Occluder {
        center: [x, 0.0, 0.0],
        size: [0.5, 60.0, 40.0],
        heading: 0.0,
        bucket: None,
    }
}

/// Whether player 1's view lists player 2, with `settings`.
fn sees_two(world: &World<()>, viewer: &mut Viewer, settings: &Settings, now: Instant) -> bool {
    let mut parts = world.view_parts(PlayerId::new(1), true, moment(now));
    parts.view(viewer, settings, 0);
    viewer.listed().0.contains(&PlayerId::new(2))
}

#[test]
fn a_box_keeps_a_player_out_of_another_s_view_until_visibility_is_off() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [APART, 0.0, 0.0])], now);
    let settings = Settings::default();
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
    world.name_occluder("wall", wall(APART / 2.0)).unwrap();
    assert!(!sees_two(&world, &mut Viewer::default(), &settings, now));
    let off = Settings {
        on: false,
        ..settings
    };
    assert!(sees_two(&world, &mut Viewer::default(), &off, now));
    assert!(world.unname_occluder("wall"));
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
}

#[test]
fn marks_overrule_sight_and_go_with_their_resource() {
    let now = Instant::now();
    let (one, two) = (PlayerId::new(1), Subject::Player(PlayerId::new(2)));
    let mut world = world(&[(1, [0.0; 3]), (2, [APART, 0.0, 0.0])], now);
    let settings = Settings::default();
    world.make_occluder("arena", wall(APART / 2.0)).unwrap();
    assert!(!sees_two(&world, &mut Viewer::default(), &settings, now));
    assert!(world.set_shown_to((one, two), "teams", Some(true)));
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
    world.sight_stopped("teams");
    assert!(!sees_two(&world, &mut Viewer::default(), &settings, now));
    assert!(world.set_always_shown(two, "flag", true));
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
    assert!(world.set_always_shown(two, "flag", false));
    assert!(world.set_sees_all(one, "admin", true));
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
    world.sight_stopped("admin");
    // Never shown hides even without a box.
    world.sight_stopped("arena");
    assert!(sees_two(&world, &mut Viewer::default(), &settings, now));
    assert!(world.set_shown_to((one, two), "roles", Some(false)));
    assert!(!sees_two(&world, &mut Viewer::default(), &settings, now));
    // A player who leaves takes their marks along.
    world.remove(PlayerId::new(2));
    assert_eq!(world.sight.marks().shown_to(one, two), None);
}

#[test]
fn a_resource_s_boxes_are_its_own_and_go_when_it_stops() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let id = world.make_occluder("arena", wall(0.0)).unwrap();
    assert_eq!(world.sight.occluders.ids("arena"), [id]);
    assert!(world.sight.occluders.ids("other").is_empty());
    assert!(!world.remove_occluder("other", id));
    world.resource_stopped("arena");
    assert!(world.sight.occluders.ids("arena").is_empty());
    assert!(world.sight.scene().is_empty());
}

/// The players a grenade at `at` hurts, with `settings`.
fn hurt(world: &mut World<()>, at: [f32; 3], settings: Settings, now: Instant) -> Vec<u64> {
    let timing = Timing {
        moment: moment(now),
        window: 200,
        sight: settings,
        claims: Default::default(),
    };
    let blast = Blast::Explode {
        at,
        kind: 0,
        scale: 1.0,
        owner: None,
    };
    let decisions = world.blast_order("arena", blast, timing);
    let mut victims: Vec<u64> = decisions
        .harms
        .iter()
        .map(|harm| harm.victim.get())
        .collect();
    victims.sort_unstable();
    victims
}

#[test]
fn an_explosion_does_not_hurt_a_player_a_box_shields_unless_hit_cover_is_off() {
    let now = Instant::now();
    // A grenade at x 5: player 1 is behind the wall at x 2.5, player 2 is in the open.
    let blast = [5.0, 0.0, 0.0];
    let players = [(1, [0.0; 3]), (2, [5.0, 5.0, 0.0])];
    let mut open = world(&players, now);
    assert_eq!(hurt(&mut open, blast, Settings::default(), now), [1, 2]);
    let mut walled = world(&players, now);
    walled.name_occluder("wall", wall(2.5)).unwrap();
    assert_eq!(hurt(&mut walled, blast, Settings::default(), now), [2]);
    assert_eq!(walled.sight.counts.shielded, 1);
    let off = Settings {
        hit_cover: HitCover::Off,
        ..Settings::default()
    };
    let mut walled = world(&players, now);
    walled.name_occluder("wall", wall(2.5)).unwrap();
    assert_eq!(hurt(&mut walled, blast, off, now), [1, 2]);
}

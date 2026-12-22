// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_game::map_objects::Seen;
use romevi_session::map_object::{MapObject, map_object_state};

use super::watch::{ANSWER_WAIT, LOOK_EVERY, Scene, TRIES, TRY_EVERY, WANTED_FOR, Watch};

const CASE: u64 = 0xF00D_0000_0000_BEEF;
const ARCHETYPE: u64 = 0x80_0000;
const PLACE: [f32; 3] = [10.0, 5.0, 30.0];

/// A game whose objects are what the test says, and what was given or put back.
#[derive(Default)]
struct Fake {
    objects: Vec<Seen>,
    given: Vec<(u32, u8)>,
    restored: Vec<u32>,
    /// Whether a give or restore changes the object at once.
    takes: bool,
}

impl Scene for Fake {
    fn near(&mut self) -> Option<Vec<Seen>> {
        Some(self.objects.clone())
    }
    fn model(&mut self, archetype: u64) -> Option<u64> {
        (archetype == ARCHETYPE).then_some(CASE)
    }
    fn give(&mut self, seen: &Seen, bits: u8) {
        self.given.push((seen.handle, bits));
        if self.takes {
            self.set(seen.handle, seen.state | bits);
        }
    }
    fn restore(&mut self, seen: &Seen) {
        self.restored.push(seen.handle);
        if self.takes {
            self.set(seen.handle, 0);
        }
    }
}

impl Fake {
    fn with(state: u8) -> Self {
        Self {
            objects: vec![case(1, PLACE, state)],
            ..Self::default()
        }
    }
    fn set(&mut self, handle: u32, state: u8) {
        for object in &mut self.objects {
            if object.handle == handle {
                object.state = state;
            }
        }
    }
}

fn case(handle: u32, position: [f32; 3], state: u8) -> Seen {
    Seen {
        address: 0x70_0000 + u64::from(handle) * 0x110,
        handle,
        position,
        heading: 0.0,
        state,
        archetype: ARCHETYPE,
    }
}

fn held(state: u8) -> MapObject {
    MapObject {
        model: CASE,
        position: PLACE,
        state,
    }
}

/// `n` looks one [`LOOK_EVERY`] apart from `start`; the time of the last.
fn looks(watch: &mut Watch, scene: &mut Fake, start: Instant, n: u32) -> Instant {
    let mut now = start;
    for i in 0..n {
        now = start + LOOK_EVERY * i;
        watch.look(scene, PLACE, now);
    }
    now
}

#[test]
fn an_object_first_seen_broken_is_not_news() {
    let mut watch = Watch::default();
    let mut scene = Fake::with(map_object_state::BROKEN);
    looks(&mut watch, &mut scene, Instant::now(), 3);
    assert!(watch.outgoing.is_empty());
}

#[test]
fn a_change_is_reported_once_with_the_place_it_was_first_seen_at() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake::with(0);
    watch.look(&mut scene, PLACE, start);
    // It breaks and falls a little.
    scene.objects[0].state = map_object_state::BROKEN;
    scene.objects[0].position = [10.5, 5.0, 29.0];
    watch.look(&mut scene, PLACE, start + LOOK_EVERY);
    watch.look(&mut scene, PLACE, start + LOOK_EVERY * 2);
    assert_eq!(watch.outgoing, [held(map_object_state::BROKEN)]);
    // Then looted: reported again, with both bits.
    scene.objects[0].state |= map_object_state::LOOTED;
    watch.look(&mut scene, PLACE, start + LOOK_EVERY * 3);
    assert_eq!(watch.outgoing.len(), 2);
    assert_eq!(watch.outgoing[1].state, map_object_state::KNOWN);
    assert_eq!(watch.outgoing[1].position, PLACE);
}

#[test]
fn a_look_waits_its_interval() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake::with(0);
    assert!(watch.look(&mut scene, PLACE, start));
    assert!(!watch.look(&mut scene, PLACE, start + LOOK_EVERY / 2));
    assert!(watch.look(&mut scene, PLACE, start + LOOK_EVERY));
}

#[test]
fn a_wanted_state_is_given_and_never_reported_back() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::with(0)
    };
    watch.want(&[held(map_object_state::BROKEN)], start);
    looks(&mut watch, &mut scene, start, 4);
    assert_eq!(scene.given, [(1, map_object_state::BROKEN)]);
    assert!(watch.wanted.is_empty());
    assert!(watch.outgoing.is_empty());
    assert_eq!(watch.counts.given, 1);
}

#[test]
fn a_wanted_state_not_taken_is_tried_again_and_given_up() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake::with(0);
    watch.want(&[held(map_object_state::LOOTED)], start);
    watch.look(&mut scene, PLACE, start);
    watch.look(&mut scene, PLACE, start + LOOK_EVERY);
    assert_eq!(scene.given.len(), 1, "not again before TRY_EVERY");
    let mut now = start;
    for _ in 0..TRIES + 2 {
        now += TRY_EVERY;
        watch.look(&mut scene, PLACE, now);
    }
    assert_eq!(scene.given.len(), TRIES as usize);
    assert!(watch.wanted.is_empty());
    assert_eq!(watch.counts.gave_up, 1);
}

#[test]
fn state_zero_restores_once_and_is_done() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::with(map_object_state::KNOWN)
    };
    watch.look(&mut scene, PLACE, start);
    watch.want(&[held(0)], start);
    looks(&mut watch, &mut scene, start + LOOK_EVERY, 3);
    assert_eq!(scene.restored, [1]);
    assert!(watch.wanted.is_empty());
    // Broken here again afterwards, it is news.
    scene.objects[0].state = map_object_state::BROKEN;
    watch.look(&mut scene, PLACE, start + LOOK_EVERY * 10);
    assert_eq!(watch.outgoing, [held(map_object_state::BROKEN)]);
}

#[test]
fn an_object_with_more_than_the_server_has_is_restored_then_given() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::with(map_object_state::KNOWN)
    };
    watch.look(&mut scene, PLACE, start);
    watch.want(&[held(map_object_state::BROKEN)], start);
    looks(&mut watch, &mut scene, start + LOOK_EVERY, 3);
    assert_eq!(scene.restored, [1]);
    assert_eq!(scene.given, [(1, map_object_state::BROKEN)]);
    assert_eq!(scene.objects[0].state, map_object_state::BROKEN);
    assert!(watch.outgoing.is_empty());
}

#[test]
fn a_wanted_object_that_loads_later_is_given_then() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::default()
    };
    watch.want(&[held(map_object_state::BROKEN)], start);
    looks(&mut watch, &mut scene, start, 3);
    assert!(scene.given.is_empty());
    assert_eq!(watch.wanted.len(), 1);
    scene.objects.push(case(7, PLACE, 0));
    looks(&mut watch, &mut scene, start + LOOK_EVERY * 5, 3);
    assert_eq!(scene.given, [(7, map_object_state::BROKEN)]);
    // Another object of the model further than the same place is not it.
    watch.want(&[held(map_object_state::LOOTED)], start);
    scene.objects = vec![case(9, [10.2, 5.0, 30.0], 0)];
    looks(&mut watch, &mut scene, start + LOOK_EVERY * 10, 2);
    assert_eq!(scene.given.len(), 1);
}

#[test]
fn a_wanted_state_waits_no_longer_than_its_time() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake::default();
    watch.want(&[held(map_object_state::BROKEN)], start);
    watch.look(
        &mut scene,
        PLACE,
        start + WANTED_FOR + Duration::from_secs(1),
    );
    assert!(watch.wanted.is_empty());
}

/// The player breaks the case here; the look after reports it. The time of that look.
fn broken_here(watch: &mut Watch, scene: &mut Fake, start: Instant) -> Instant {
    watch.look(scene, PLACE, start);
    scene.objects[0].state = map_object_state::BROKEN;
    let reported = start + LOOK_EVERY;
    watch.look(scene, PLACE, reported);
    assert_eq!(watch.outgoing, [held(map_object_state::BROKEN)]);
    reported
}

#[test]
fn an_order_older_than_this_game_s_report_never_puts_the_object_back() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::with(0)
    };
    let reported = broken_here(&mut watch, &mut scene, start);
    // Orders the server decided before the report came: a reset and a looting.
    watch.want(&[held(0)], reported);
    watch.look(&mut scene, PLACE, reported + LOOK_EVERY);
    watch.want(&[held(map_object_state::LOOTED)], reported);
    watch.look(&mut scene, PLACE, reported + LOOK_EVERY * 2);
    assert!(scene.restored.is_empty(), "never put back: no jump back");
    assert_eq!(
        scene.given,
        [(1, map_object_state::LOOTED)],
        "only added to"
    );
    assert_eq!(scene.objects[0].state, map_object_state::KNOWN);
    assert_eq!(watch.counts.older, 2);
    // The answer to the report holds both bits; a reset after it is the server's word again.
    watch.want(&[held(map_object_state::KNOWN)], reported);
    watch.look(&mut scene, PLACE, reported + LOOK_EVERY * 3);
    assert!(scene.restored.is_empty());
    watch.want(&[held(0)], reported);
    watch.look(&mut scene, PLACE, reported + LOOK_EVERY * 4);
    assert_eq!(scene.restored, [1]);
    assert_eq!(watch.outgoing.len(), 1, "nothing given was reported back");
}

#[test]
fn a_report_left_unanswered_stops_holding_orders_back_after_its_wait() {
    let start = Instant::now();
    let mut watch = Watch::default();
    let mut scene = Fake {
        takes: true,
        ..Fake::with(0)
    };
    let reported = broken_here(&mut watch, &mut scene, start);
    let late = reported + ANSWER_WAIT;
    watch.look(&mut scene, PLACE, late);
    watch.want(&[held(0)], late);
    watch.look(&mut scene, PLACE, late + LOOK_EVERY);
    assert_eq!(scene.restored, [1]);
    assert_eq!(watch.counts.older, 0);
}

#[test]
fn the_server_s_word_replaces_what_it_said_of_the_same_object_and_clear_forgets() {
    let start = Instant::now();
    let mut watch = Watch::default();
    watch.want(&[held(map_object_state::BROKEN)], start);
    watch.want(
        &[MapObject {
            position: [10.05, 5.0, 30.0],
            ..held(map_object_state::KNOWN)
        }],
        start,
    );
    assert_eq!(watch.wanted.len(), 1);
    assert_eq!(watch.wanted[0].object.state, map_object_state::KNOWN);
    watch.clear();
    assert!(watch.wanted.is_empty());
}

#[test]
fn leaving_a_server_puts_back_only_what_it_changed() {
    let start = Instant::now();
    let elsewhere = [PLACE[0] + 5.0, PLACE[1], PLACE[2]];
    // One object the server broke, and one that was looted before this game saw it.
    let mut game = Fake {
        objects: vec![
            case(1, PLACE, 0),
            case(2, elsewhere, map_object_state::LOOTED),
        ],
        takes: true,
        ..Fake::default()
    };
    let mut watch = Watch::default();
    let broken = MapObject {
        model: CASE,
        position: PLACE,
        state: map_object_state::BROKEN,
    };
    watch.want(&[broken], start);
    assert!(watch.look(&mut game, PLACE, start));
    assert_eq!(game.given, [(1, map_object_state::BROKEN)]);
    assert!(watch.holds());
    watch.give_back(&mut game);
    assert_eq!(game.restored, [1]);
    watch.clear();
    assert!(!watch.holds());
}

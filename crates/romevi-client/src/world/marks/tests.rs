// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blips and markers against fakes of the game's natives: what each order makes the frame do.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::order::marks::{self, Blip, Marker};
use romevi_session::order::{BlipDrop, BlipMove, BlipPut, MarkerDrop, MarkerPut, MarksClear};

use super::Marks;
use super::blips::{Map, PER_FRAME};
use super::glide::{Glide, JUMP};
use super::markers::{self as drawn, Draw};

/// The game's blips and markers by hand, and every call made, in order.
#[derive(Default)]
struct Fake {
    next: i64,
    live: BTreeMap<i64, [f32; 3]>,
    calls: Vec<String>,
    /// Where each target is in this game, if it has it.
    targets: BTreeMap<(Option<u64>, Option<u32>), [f32; 3]>,
    /// Markers the game refuses.
    full: bool,
}

impl Fake {
    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
}

impl Map for Fake {
    fn add(&mut self, position: [f32; 3], radius: Option<f32>, every_zoom: bool) -> Option<i64> {
        self.next += 1;
        self.live.insert(self.next, position);
        let zoom = if every_zoom { " every zoom" } else { "" };
        self.calls.push(match radius {
            Some(radius) => format!("area {} at {} r{radius}{zoom}", self.next, position[0]),
            None => format!("add {} at {}{zoom}", self.next, position[0]),
        });
        Some(self.next)
    }
    fn sprite(&mut self, blip: i64, sprite: u32) {
        self.calls.push(format!("sprite {blip} {sprite}"));
    }
    fn scale(&mut self, blip: i64, scale: f32) {
        self.calls.push(format!("scale {blip} {scale}"));
    }
    fn flashing(&mut self, blip: i64, flashing: bool) {
        self.calls.push(format!("flash {blip} {flashing}"));
    }
    fn colour(&mut self, blip: i64, colour: Option<u32>) {
        self.calls.push(match colour {
            Some(colour) => format!("colour {blip} {colour}"),
            None => format!("colour {blip} own"),
        });
    }
    fn label(&mut self, blip: i64, words: &str) {
        self.calls.push(format!("label {blip} {words}"));
    }
    fn place(&mut self, blip: i64, position: [f32; 3]) {
        self.live.insert(blip, position);
        self.calls.push(format!("place {blip} at {}", position[0]));
    }
    fn exists(&mut self, blip: i64) -> bool {
        self.live.contains_key(&blip)
    }
    fn remove(&mut self, blip: i64) {
        self.live.remove(&blip);
        self.calls.push(format!("remove {blip}"));
    }
    fn target(&mut self, player: Option<u64>, entity: Option<u32>) -> Option<[f32; 3]> {
        self.targets.get(&(player, entity)).copied()
    }
}

impl Draw for Fake {
    fn make(&mut self, marker: &Marker) -> Option<i32> {
        if self.full {
            self.calls.push(format!("refused {}", marker.id));
            return None;
        }
        self.next += 1;
        self.calls
            .push(format!("marker {} as {}", marker.id, self.next));
        Some(self.next as i32)
    }
    fn remove(&mut self, handle: i32) {
        self.calls.push(format!("unmark {handle}"));
    }
}

/// The clock the tests' frames start at.
fn start() -> Instant {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    *START
}

fn blip(id: u32, x: f32) -> Blip {
    Blip {
        id,
        position: [x, 0.0, 0.0],
        sprite: None,
        scale: 1.0,
        radius: None,
        player: None,
        entity: None,
        flashing: false,
        label: None,
        colour: None,
        every_zoom: false,
    }
}

fn put(resource: &str, blips: Vec<Blip>) -> Order {
    Order::BlipPut(BlipPut {
        resource: resource.to_owned(),
        blips,
    })
}

fn marker(id: u32, x: f32) -> Marker {
    Marker {
        id,
        shape: marks::CYLINDER,
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        radius: 1.0,
        height: 2.0,
        colour: 0x9608_5F9C,
        alpha: 1.0,
    }
}

fn mark(resource: &str, markers: Vec<Marker>) -> Order {
    Order::MarkerPut(MarkerPut {
        resource: resource.to_owned(),
        markers,
    })
}

#[test]
fn a_blip_put_twice_is_made_once_and_a_change_is_only_the_change() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    marks.take(&put("shops", vec![blip(1, 10.0)]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 1 at 10"]);
    marks.take(&put("shops", vec![blip(1, 10.0)]));
    marks.blips.frame(&mut game, true, start());
    marks.blips.frame(&mut game, true, start());
    assert!(game.calls().is_empty());
    // An icon, a scale and flashing; then a move.
    let mut changed = blip(1, 10.0);
    changed.sprite = Some(77);
    changed.scale = 2.0;
    changed.flashing = true;
    marks.take(&put("shops", vec![changed.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["sprite 1 77", "scale 1 2", "flash 1 true"]);
    changed.position[0] = 30.0;
    changed.flashing = false;
    marks.take(&put("shops", vec![changed.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["place 1 at 30", "flash 1 false"]);
    // An icon cannot be taken off, nor a point become an area: the blip is made again.
    changed.sprite = None;
    marks.take(&put("shops", vec![changed.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["remove 1", "add 2 at 30", "scale 2 2"]);
    changed.radius = Some(80.0);
    marks.take(&put("shops", vec![changed]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["remove 2", "area 3 at 30 r80", "scale 3 2"]);
}

#[test]
fn a_drop_of_an_unknown_blip_is_ignored_and_a_clear_takes_only_its_resources() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    marks.take(&put("shops", vec![blip(1, 1.0), blip(2, 2.0)]));
    marks.take(&put("jobs", vec![blip(3, 3.0)]));
    marks.take(&mark("shops", vec![marker(1, 1.0)]));
    marks.take(&mark("jobs", vec![marker(2, 2.0)]));
    marks.blips.frame(&mut game, true, start());
    marks.markers.frame(&mut game, Some([0.0; 3]));
    assert_eq!(game.calls().len(), 5);
    assert_eq!(marks.blips.counts(), (3, 3));
    assert_eq!(marks.markers.counts(), (2, 2));
    marks.take(&Order::BlipDrop(BlipDrop { ids: vec![99] }));
    marks.take(&Order::MarkerDrop(MarkerDrop { ids: vec![99] }));
    marks.blips.frame(&mut game, true, start());
    assert!(game.calls().is_empty());
    marks.take(&Order::MarksClear(MarksClear {
        resource: Some("shops".into()),
    }));
    marks.blips.frame(&mut game, true, start());
    marks.markers.frame(&mut game, Some([0.0; 3]));
    assert_eq!(game.calls(), ["remove 1", "remove 2", "unmark 4"]);
    assert_eq!(marks.blips.counts(), (1, 1));
    assert_eq!(marks.markers.counts(), (1, 1));
    marks.take(&Order::MarksClear(MarksClear { resource: None }));
    marks.blips.frame(&mut game, true, start());
    marks.markers.frame(&mut game, Some([0.0; 3]));
    assert_eq!(game.calls(), ["remove 3", "unmark 5"]);
}

#[test]
fn a_following_blip_rides_its_copy_and_else_where_the_server_says() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    let mut follows = blip(1, 5.0);
    follows.entity = Some(1_048_600);
    marks.take(&put("valet", vec![follows]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 1 at 5"]);
    marks.take(&Order::BlipMove(BlipMove {
        blips: vec![(1, [500.0, 0.0, 0.0])],
    }));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["place 1 at 500"]);
    // A copy close by: the blip goes where it is, once it moved half a metre.
    let target = (None, Some(1_048_600));
    for x in [20.0, 20.2, 21.0] {
        game.targets.insert(target, [x, 0.0, 0.0]);
        marks.blips.frame(&mut game, true, start());
    }
    assert_eq!(game.calls(), ["place 1 at 20", "place 1 at 21"]);
}

#[test]
fn out_of_the_world_nothing_shows_and_a_lost_blip_is_made_again() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    marks.take(&put("shops", vec![blip(1, 1.0)]));
    marks.blips.frame(&mut game, false, start());
    assert!(game.calls().is_empty());
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 1 at 1"]);
    marks.blips.frame(&mut game, false, start());
    assert_eq!(game.calls(), ["remove 1"]);
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 2 at 1"]);
    game.live.clear();
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 3 at 1"]);
    marks.take(&mark("shops", vec![marker(1, 1.0)]));
    marks.markers.frame(&mut game, Some([0.0; 3]));
    marks.markers.frame(&mut game, None);
    assert_eq!(game.calls(), ["marker 1 as 4", "unmark 4"]);
}

#[test]
fn at_most_a_few_blips_are_made_a_frame() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    marks.take(&put(
        "shops",
        (1..=40).map(|id| blip(id, id as f32)).collect(),
    ));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls().len(), PER_FRAME);
    marks.blips.frame(&mut game, true, start());
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls().len(), 40 - PER_FRAME);
    assert_eq!(game.live.len(), 40);
}

#[test]
fn only_the_nearest_markers_are_drawn_a_few_a_frame_and_a_refused_one_waits() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    // Thirty markers a metre apart, and one far away.
    let mut many: Vec<Marker> = (1..=30).map(|id| marker(id, id as f32)).collect();
    many.push(marker(99, 500.0));
    marks.take(&mark("race", many));
    let me = Some([0.0; 3]);
    marks.markers.frame(&mut game, me);
    assert_eq!(
        game.calls(),
        [
            "marker 1 as 1",
            "marker 2 as 2",
            "marker 3 as 3",
            "marker 4 as 4"
        ]
    );
    for _ in 0..10 {
        marks.markers.frame(&mut game, me);
    }
    assert_eq!(marks.markers.counts(), (31, drawn::MAX_ALIVE));
    // Walking away past the keeping range takes them down.
    game.calls();
    marks.markers.frame(&mut game, Some([-200.0, 0.0, 0.0]));
    assert_eq!(marks.markers.counts(), (31, 0));
    // A refused marker is tried again only after a wait.
    game.calls();
    game.full = true;
    marks.markers.frame(&mut game, me);
    assert_eq!(game.calls().len(), drawn::PER_FRAME);
    game.full = false;
    marks.markers.frame(&mut game, me);
    assert_eq!(
        game.calls(),
        [
            "marker 5 as 17",
            "marker 6 as 18",
            "marker 7 as 19",
            "marker 8 as 20"
        ]
    );
    for _ in 0..drawn::RETRY_FRAMES {
        marks.markers.frame(&mut game, me);
    }
    assert_eq!(marks.markers.counts(), (31, drawn::MAX_ALIVE));
    // Markers 5 to 20 are drawn; a changed one is made again.
    game.calls();
    marks.take(&mark("race", vec![marker(20, 0.5)]));
    marks.markers.frame(&mut game, me);
    assert_eq!(game.calls(), ["unmark 32", "marker 20 as 33"]);
}

#[test]
fn a_blip_s_colour_and_label_are_given_once_and_a_label_taken_away_makes_it_again() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    let mut named = blip(1, 10.0);
    named.colour = Some(7);
    named.label = Some("Bank".into());
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    // The label is given last.
    assert_eq!(game.calls(), ["add 1 at 10", "colour 1 7", "label 1 Bank"]);
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert!(game.calls().is_empty());
    // A colour change is the colour alone; its own colour again is asked for.
    named.colour = Some(9);
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["colour 1 9"]);
    named.colour = None;
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["colour 1 own"]);
    named.label = Some("Bank (robbed)".into());
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["label 1 Bank (robbed)"]);
    // Without a label, the game's blip is made again, nameless.
    named.label = None;
    marks.take(&put("shops", vec![named.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["remove 1", "add 2 at 10"]);
}

#[test]
fn a_lost_blip_made_again_gets_its_colour_and_label_again() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    let mut named = blip(1, 10.0);
    named.colour = Some(7);
    named.label = Some("Bank".into());
    marks.take(&put("shops", vec![named]));
    marks.blips.frame(&mut game, true, start());
    game.calls();
    // The game lost it.
    game.live.clear();
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 2 at 10", "colour 2 7", "label 2 Bank"]);
}

#[test]
fn a_blip_seen_at_every_zoom_is_made_so_and_made_again_when_that_changes() {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    let mut far = blip(1, 10.0);
    far.sprite = Some(77);
    far.every_zoom = true;
    marks.take(&put("shops", vec![far.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 1 at 10 every zoom", "sprite 1 77"]);
    marks.take(&put("shops", vec![far.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert!(game.calls().is_empty());
    // The game's style is given as a blip is made: a change makes it again, both ways.
    far.every_zoom = false;
    marks.take(&put("shops", vec![far.clone()]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["remove 1", "add 2 at 10", "sprite 2 77"]);
    far.every_zoom = true;
    far.radius = Some(50.0);
    marks.take(&put("shops", vec![far]));
    marks.blips.frame(&mut game, true, start());
    assert_eq!(
        game.calls(),
        ["remove 2", "area 3 at 10 r50 every zoom", "sprite 3 77"]
    );
}

/// A game's frame time at sixty frames a second.
const FRAME: Duration = Duration::from_micros(16_667);

/// The server tells where blip 1's target is.
fn tell(marks: &mut Marks, x: f32) {
    marks.take(&Order::BlipMove(BlipMove {
        blips: vec![(1, [x, 0.0, 0.0])],
    }));
}

/// A following blip at 0 whose target has no copy here, told it is at 0.
fn far_blip() -> (Marks, Fake) {
    let (mut marks, mut game) = (Marks::default(), Fake::default());
    let mut follows = blip(1, 0.0);
    follows.player = Some(7);
    marks.take(&put("race", vec![follows]));
    tell(&mut marks, 0.0);
    marks.blips.frame(&mut game, true, start());
    assert_eq!(game.calls(), ["add 1 at 0"]);
    (marks, game)
}

/// Where the game placed blip 1, in order, over `frames` frames from `from`.
fn placed(marks: &mut Marks, game: &mut Fake, from: Instant, frames: u32) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            marks.blips.frame(game, true, from + FRAME * frame);
            game.calls()
        })
        .map(|call| call["place 1 at ".len()..].parse().unwrap())
        .collect()
}

#[test]
fn a_far_blip_glides_to_the_place_told_in_small_steps() {
    let (mut marks, mut game) = far_blip();
    let told = start() + Duration::from_secs(1);
    tell(&mut marks, 30.0);
    let places = placed(&mut marks, &mut game, told, 120);
    assert!(places.len() > 10, "{places:?}");
    let mut last = 0.0;
    for place in &places {
        assert!(place - last <= 2.0, "a step from {last} to {place}");
        last = *place;
    }
    assert_eq!(last, 30.0);
    // Told nothing more, it stays where it got to.
    let later = told + FRAME * 120;
    assert!(placed(&mut marks, &mut game, later, 60).is_empty());
}

#[test]
fn a_far_blip_told_a_place_far_off_is_put_there_at_once() {
    let (mut marks, mut game) = far_blip();
    tell(&mut marks, JUMP * 5.0);
    let places = placed(&mut marks, &mut game, start() + Duration::from_secs(1), 30);
    assert_eq!(places, [JUMP * 5.0]);
}

#[test]
fn a_blip_whose_target_has_a_copy_ignores_the_glide() {
    let (mut marks, mut game) = far_blip();
    tell(&mut marks, 30.0);
    game.targets.insert((Some(7), None), [12.0, 0.0, 0.0]);
    let copied = start() + Duration::from_secs(1);
    let places = placed(&mut marks, &mut game, copied, 30);
    assert_eq!(places, [12.0]);
    // The copy gone, the blip glides on from the copy's place to the next place told.
    game.targets.clear();
    tell(&mut marks, 30.0);
    let places = placed(&mut marks, &mut game, copied + FRAME * 30, 60);
    assert!(
        places.first().is_some_and(|first| first - 12.0 <= 2.0),
        "{places:?}"
    );
    assert_eq!(places.last(), Some(&30.0));
}

#[test]
fn a_far_blip_stays_where_its_copy_was_last_and_not_where_it_was_told_before() {
    let (mut marks, mut game) = far_blip();
    game.targets.insert((Some(7), None), [40.0, 0.0, 0.0]);
    let copied = start() + Duration::from_secs(1);
    assert_eq!(placed(&mut marks, &mut game, copied, 30), [40.0]);
    // The target stands: the server has nothing new to tell.
    game.targets.clear();
    assert!(placed(&mut marks, &mut game, copied + FRAME * 30, 60).is_empty());
}

#[test]
fn a_following_blip_put_again_goes_where_the_server_has_its_target_now() {
    let (mut marks, mut game) = far_blip();
    let mut again = blip(1, JUMP * 3.0);
    again.player = Some(7);
    marks.take(&put("race", vec![again]));
    let later = start() + Duration::from_secs(1);
    assert_eq!(placed(&mut marks, &mut game, later, 30), [JUMP * 3.0]);
}

/// The five seconds between the tells of a blip whose target is more than a kilometre away.
const DISTANT_TELLS: Duration = Duration::from_secs(5);

/// A glide from 0 told `x` `after` the place it stood at was told.
fn glide_after(x: f32, after: Duration) -> (Glide, Instant) {
    let mut glide = Glide::new([0.0; 3], start());
    let told = start() + after;
    glide.told([x, 0.0, 0.0], told);
    (glide, told)
}

#[test]
fn a_blip_told_five_seconds_apart_glides_over_five_seconds() {
    let (glide, told) = glide_after(30.0, DISTANT_TELLS);
    assert_eq!(glide.at(told + DISTANT_TELLS / 2)[0], 15.0);
    assert!(!glide.arrived(told + DISTANT_TELLS - FRAME));
    assert!(glide.arrived(told + DISTANT_TELLS));
    assert_eq!(glide.at(told + DISTANT_TELLS)[0], 30.0);
}

#[test]
fn a_long_step_made_at_a_drive_s_speed_glides() {
    let (glide, told) = glide_after(JUMP * 2.0, DISTANT_TELLS);
    assert_eq!(glide.at(told)[0], 0.0);
    assert_eq!(glide.at(told + DISTANT_TELLS / 2)[0], JUMP);
}

#[test]
fn a_long_step_made_faster_than_anything_moves_is_a_jump() {
    let (glide, told) = glide_after(JUMP * 2.0, Duration::from_secs(1));
    assert_eq!(glide.at(told)[0], JUMP * 2.0);
}

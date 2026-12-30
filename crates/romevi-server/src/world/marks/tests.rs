// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry alone, with a world of its own: who is given what, following blips, and who is
//! inside a marker.

use super::*;
use romevi_session::entity::EntityId;
use romevi_session::order::marks;
use romevi_session::{Order, PlayerId};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// A world by hand.
#[derive(Default)]
struct World {
    players: BTreeMap<PlayerId, Seen>,
    entities: BTreeMap<EntityId, ([f32; 3], u32)>,
}

impl View for World {
    fn players(&self) -> Vec<PlayerId> {
        self.players.keys().copied().collect()
    }
    fn player(&self, id: PlayerId) -> Option<Seen> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: EntityId) -> Option<([f32; 3], u32)> {
        self.entities.get(&id).copied()
    }
}

impl World {
    fn join(&mut self, id: u64, at: [f32; 3]) -> PlayerId {
        let id = PlayerId::new(id);
        self.players.insert(
            id,
            Seen {
                bucket: 0,
                position: Some(at),
                active: true,
            },
        );
        id
    }

    fn at(&mut self, id: PlayerId, at: [f32; 3]) {
        if let Some(seen) = self.players.get_mut(&id) {
            seen.position = Some(at);
        }
    }

    fn bucket(&mut self, id: PlayerId, bucket: u32) {
        if let Some(seen) = self.players.get_mut(&id) {
            seen.bucket = bucket;
        }
    }
}

const SHOP: [f32; 3] = [-990.0, -2700.0, 20.0];
/// The hash of the game's colour name `color_yellow`.
const YELLOW: u32 = 0x9608_5F9C;

fn blip_at(position: [f32; 3]) -> NewBlip {
    NewBlip {
        position,
        target: None,
        sprite: None,
        scale: 1.0,
        radius: None,
        flashing: false,
        every_zoom: false,
        label: None,
        colour: None,
        audience: Audience::Everyone,
        bucket: None,
    }
}

fn marker_at(position: [f32; 3]) -> NewMarker {
    NewMarker {
        shape: Shape::Cylinder,
        position,
        radius: 1.0,
        height: 2.0,
        rotation: [0.0; 3],
        colour: YELLOW,
        alpha: 0.6,
        trigger: true,
        audience: Audience::Everyone,
        bucket: None,
    }
}

/// The packets sent, by kind and player: `put 1: 12`, `drop 1: 12`, `move 1: 12`,
/// `clear 1`, `clear 1: shops`, `mput 1: 3`, `mdrop 1: 3`.
fn sent(marks: &mut Marks) -> Vec<String> {
    let ids = |list: Vec<u32>| {
        list.iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",")
    };
    marks
        .take_sends()
        .into_iter()
        .map(|(player, order)| {
            let p = player.get();
            match order {
                Order::BlipPut(put) => {
                    format!("put {p}: {}", ids(put.blips.iter().map(|b| b.id).collect()))
                }
                Order::BlipDrop(gone) => format!("drop {p}: {}", ids(gone.ids)),
                Order::BlipMove(moved) => {
                    format!(
                        "move {p}: {}",
                        ids(moved.blips.iter().map(|b| b.0).collect())
                    )
                }
                Order::MarkerPut(put) => {
                    format!(
                        "mput {p}: {}",
                        ids(put.markers.iter().map(|m| m.id).collect())
                    )
                }
                Order::MarkerDrop(gone) => format!("mdrop {p}: {}", ids(gone.ids)),
                Order::MarksClear(clear) => match clear.resource {
                    None => format!("clear {p}"),
                    Some(name) => format!("clear {p}: {name}"),
                },
                other => panic!("not a mark: {other:?}"),
            }
        })
        .collect()
}

/// What resources heard: `entered 3 by 1`, `left 3 by 1`.
fn told(marks: &mut Marks) -> Vec<String> {
    marks
        .take_fired()
        .into_iter()
        .map(|fired| {
            let (hook, args) = fired.hook();
            let word = if fired.entered { "entered" } else { "left" };
            assert_eq!(
                hook,
                if fired.entered {
                    "Marker.OnEntered"
                } else {
                    "Marker.OnLeft"
                }
            );
            assert_eq!(args[1], fired.player.get());
            format!("{word} {} by {}", fired.marker, fired.player.get())
        })
        .collect()
}

#[test]
fn a_game_is_given_what_it_should_see_and_nothing_before_its_stream_opens() {
    let (mut world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    let two = world.join(2, SHOP);
    let shop = marks.add_blip(&world, "shops", blip_at(SHOP), now).unwrap();
    // Nobody's stream is open: nothing is sent.
    assert!(sent(&mut marks).is_empty());
    marks.ready(&world, one);
    assert_eq!(marks.ready_ids(), [one]);
    assert_eq!(sent(&mut marks), [format!("put 1: {shop}")]);
    // Only for player two.
    let mut new = blip_at(SHOP);
    new.audience = Audience::Players([two].into());
    let private = marks.add_blip(&world, "shops", new, now).unwrap();
    assert!(sent(&mut marks).is_empty());
    marks.ready(&world, two);
    assert_eq!(sent(&mut marks), [format!("put 2: {shop},{private}")]);
    // A change goes to those who see it; another audience drops it where it is not seen.
    marks
        .set_blip(&world, "shops", shop, BlipChange::Scale(2.0), now)
        .unwrap();
    assert_eq!(
        sent(&mut marks),
        [format!("put 1: {shop}"), format!("put 2: {shop}")]
    );
    marks
        .set_blip(
            &world,
            "shops",
            private,
            BlipChange::Audience(Audience::Players([one].into())),
            now,
        )
        .unwrap();
    assert_eq!(
        sent(&mut marks),
        [format!("put 1: {private}"), format!("drop 2: {private}")]
    );
    // Another resource cannot touch it; deleting drops it everywhere.
    assert_eq!(
        marks.set_blip(&world, "other", shop, BlipChange::Scale(3.0), now),
        Err(Problem::Gone)
    );
    assert!(!marks.remove_blip(&world, "other", shop));
    assert!(marks.remove_blip(&world, "shops", shop));
    assert_eq!(
        sent(&mut marks),
        [format!("drop 1: {shop}"), format!("drop 2: {shop}")]
    );
    // A closed stream is given nothing.
    marks.unready(one);
    let ring = marks.add_marker("shops", marker_at(SHOP)).unwrap();
    assert_eq!(sent(&mut marks), [format!("mput 2: {ring}")]);
    // A stream after one that gave the game something starts with a clear.
    marks.ready(&world, one);
    assert_eq!(
        sent(&mut marks),
        [
            "clear 1".to_owned(),
            format!("put 1: {private}"),
            format!("mput 1: {ring}")
        ]
    );
}

#[test]
fn routing_buckets_decide_what_a_game_shows() {
    let (mut world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    marks.ready(&world, one);
    sent(&mut marks);
    let mut new = blip_at(SHOP);
    new.bucket = Some(5);
    let arena = marks.add_blip(&world, "arena", new, now).unwrap();
    let mut new = marker_at(SHOP);
    new.bucket = Some(5);
    let ring = marks.add_marker("arena", new).unwrap();
    let anywhere = marks.add_blip(&world, "arena", blip_at(SHOP), now).unwrap();
    assert_eq!(sent(&mut marks), [format!("put 1: {anywhere}")]);
    // Into bucket 5 (as the server's own move does): its things come, the others stay.
    world.bucket(one, 5);
    marks.refresh(&world, one);
    assert_eq!(
        sent(&mut marks),
        [format!("put 1: {arena}"), format!("mput 1: {ring}")]
    );
    // Back to 0, found by the maintenance alone.
    world.bucket(one, 0);
    marks.maintain(&world, now);
    assert_eq!(
        sent(&mut marks),
        [format!("drop 1: {arena}"), format!("mdrop 1: {ring}")]
    );
}

#[test]
fn a_blip_that_follows_goes_with_its_target_and_far_games_are_told_where_it_is() {
    let (mut world, mut marks, start) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    let far = world.join(2, [SHOP[0] + 1000.0, SHOP[1], SHOP[2]]);
    let van = EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + 40).unwrap();
    world.entities.insert(van, (SHOP, 0));
    marks.ready(&world, one);
    marks.ready(&world, far);
    sent(&mut marks);
    let mut new = blip_at([0.0; 3]);
    new.target = Some(Target::Entity(van));
    let blip = marks.add_blip(&world, "valet", new, start).unwrap();
    // It starts where its target is.
    assert_eq!(marks.blip(blip).unwrap().position, SHOP);
    assert_eq!(marks.blip_position(&world, blip), Some(SHOP));
    assert_eq!(
        sent(&mut marks),
        [format!("put 1: {blip}"), format!("put 2: {blip}")]
    );
    // A small move is not sent; a big one is, only to the game far away, at most every second.
    let mut now = start + MAINTAIN_EVERY;
    world
        .entities
        .insert(van, ([SHOP[0] + 2.0, SHOP[1], SHOP[2]], 0));
    marks.maintain(&world, now);
    assert!(sent(&mut marks).is_empty());
    world
        .entities
        .insert(van, ([SHOP[0] + 20.0, SHOP[1], SHOP[2]], 0));
    now += MAINTAIN_EVERY;
    marks.maintain(&world, now);
    assert!(sent(&mut marks).is_empty(), "less than a second since");
    now = start + MOVE_EVERY + MAINTAIN_EVERY;
    marks.maintain(&world, now);
    assert_eq!(sent(&mut marks), [format!("move 2: {blip}")]);
    assert_eq!(
        marks.blip_position(&world, blip).unwrap()[0],
        SHOP[0] + 20.0
    );
    // Its target's bucket is its own.
    world
        .entities
        .insert(van, ([SHOP[0] + 20.0, SHOP[1], SHOP[2]], 3));
    now += MAINTAIN_EVERY;
    marks.maintain(&world, now);
    assert_eq!(
        sent(&mut marks),
        [format!("drop 1: {blip}"), format!("drop 2: {blip}")]
    );
    world.bucket(far, 3);
    now += MAINTAIN_EVERY;
    marks.maintain(&world, now);
    assert_eq!(sent(&mut marks), [format!("put 2: {blip}")]);
    // Its target gone, it goes.
    world.entities.remove(&van);
    now += MAINTAIN_EVERY;
    marks.maintain(&world, now);
    assert_eq!(sent(&mut marks), [format!("drop 2: {blip}")]);
    assert!(marks.blip(blip).is_none());
    // Following what is not there fails.
    let mut new = blip_at([0.0; 3]);
    new.target = Some(Target::Entity(van));
    assert_eq!(
        marks.add_blip(&world, "valet", new, now),
        Err(Problem::Gone)
    );
}

#[test]
fn a_player_who_leaves_takes_the_blips_that_followed_them() {
    let (mut world, mut marks, start) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    let two = world.join(2, SHOP);
    marks.ready(&world, one);
    marks.ready(&world, two);
    marks.maintain(&world, start);
    sent(&mut marks);
    let mut new = blip_at([0.0; 3]);
    new.target = Some(Target::Player(two));
    let follows = marks.add_blip(&world, "police", new, start).unwrap();
    let mut new = blip_at(SHOP);
    new.audience = Audience::Players([one, two].into());
    let listed = marks.add_blip(&world, "police", new, start).unwrap();
    let ring = marks.add_marker("police", marker_at(SHOP)).unwrap();
    sent(&mut marks);
    marks.maintain(&world, start + MAINTAIN_EVERY);
    assert_eq!(
        told(&mut marks),
        [
            format!("entered {ring} by 1"),
            format!("entered {ring} by 2")
        ]
    );
    world.players.remove(&two);
    marks.maintain(&world, start + MAINTAIN_EVERY * 2);
    assert!(marks.blip(follows).is_none());
    assert_eq!(sent(&mut marks), [format!("drop 1: {follows}")]);
    assert_eq!(
        marks.blip(listed).unwrap().audience,
        Audience::Players([one].into())
    );
    assert_eq!(told(&mut marks), [format!("left {ring} by 2")]);
    assert_eq!(marks.marker_players("police", ring), Some(vec![one]));
}

#[test]
fn inside_a_marker_is_across_its_radius_and_up_its_height_and_the_edge_does_not_flicker() {
    let (mut world, mut marks, start) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, [SHOP[0] + 5.0, SHOP[1], SHOP[2]]);
    marks.ready(&world, one);
    let ring = marks.add_marker("shops", marker_at(SHOP)).unwrap();
    let mut now = start;
    let mut step = |world: &World, marks: &mut Marks| {
        now += MAINTAIN_EVERY;
        marks.maintain(world, now);
        told(marks)
    };
    assert!(step(&world, &mut marks).is_empty());
    // Inside: within 1 m across, from half a metre under the base to the top (2 m up).
    world.at(one, [SHOP[0] + 0.9, SHOP[1], SHOP[2] + 1.0]);
    assert_eq!(step(&world, &mut marks), [format!("entered {ring} by 1")]);
    // A little past the edge is still inside; well past it is out.
    world.at(one, [SHOP[0] + 1.2, SHOP[1], SHOP[2] + 1.0]);
    assert!(step(&world, &mut marks).is_empty());
    world.at(one, [SHOP[0] + 1.4, SHOP[1], SHOP[2] + 1.0]);
    assert_eq!(step(&world, &mut marks), [format!("left {ring} by 1")]);
    // Coming back at 1.2 m is not inside yet.
    world.at(one, [SHOP[0] + 1.2, SHOP[1], SHOP[2] + 1.0]);
    assert!(step(&world, &mut marks).is_empty());
    // Under and over.
    world.at(one, [SHOP[0], SHOP[1], SHOP[2] - 0.4]);
    assert_eq!(step(&world, &mut marks), [format!("entered {ring} by 1")]);
    world.at(one, [SHOP[0], SHOP[1], SHOP[2] + 3.0]);
    assert_eq!(step(&world, &mut marks), [format!("left {ring} by 1")]);
    // Dead (or out of the world), nobody is inside.
    world.at(one, SHOP);
    world.players.get_mut(&one).unwrap().active = false;
    assert!(step(&world, &mut marks).is_empty());
    world.players.get_mut(&one).unwrap().active = true;
    assert_eq!(step(&world, &mut marks), [format!("entered {ring} by 1")]);
    // Out of its bucket, or of its audience, is out.
    marks
        .set_marker("shops", ring, MarkerChange::Bucket(Some(0)))
        .unwrap();
    world.bucket(one, 2);
    assert_eq!(step(&world, &mut marks), [format!("left {ring} by 1")]);
    world.bucket(one, 0);
    assert_eq!(step(&world, &mut marks), [format!("entered {ring} by 1")]);
    marks
        .set_marker(
            "shops",
            ring,
            MarkerChange::Audience(Audience::Players(BTreeSet::new())),
        )
        .unwrap();
    assert_eq!(step(&world, &mut marks), [format!("left {ring} by 1")]);
    // A marker that only draws has nobody inside.
    let mut new = marker_at(SHOP);
    new.trigger = false;
    let drawn = marks.add_marker("shops", new).unwrap();
    assert!(step(&world, &mut marks).is_empty());
    assert_eq!(marks.marker_players("shops", drawn), Some(Vec::new()));
    // Deleting a marker with a player inside tells them they left.
    marks
        .set_marker("shops", ring, MarkerChange::Audience(Audience::Everyone))
        .unwrap();
    assert_eq!(step(&world, &mut marks), [format!("entered {ring} by 1")]);
    assert!(marks.remove_marker("shops", ring));
    assert_eq!(told(&mut marks), [format!("left {ring} by 1")]);
}

#[test]
fn a_resource_that_stops_takes_its_marks_with_one_clear_and_no_goodbyes() {
    let (mut world, mut marks, start) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    let two = world.join(2, SHOP);
    marks.ready(&world, one);
    marks.ready(&world, two);
    let mut new = blip_at(SHOP);
    new.audience = Audience::Players([one].into());
    marks.add_blip(&world, "shops", new, start).unwrap();
    marks.add_marker("shops", marker_at(SHOP)).unwrap();
    let kept = marks
        .add_blip(&world, "other", blip_at(SHOP), start)
        .unwrap();
    marks.maintain(&world, start);
    sent(&mut marks);
    told(&mut marks);
    marks.stopped("shops");
    assert_eq!(sent(&mut marks), ["clear 1: shops", "clear 2: shops"]);
    assert!(told(&mut marks).is_empty());
    assert!(marks.blips_of("shops").is_empty() && marks.markers_of("shops").is_empty());
    assert_eq!(marks.blips_of("other"), [kept]);
    // Ids are not given again.
    assert!(
        marks
            .add_blip(&world, "shops", blip_at(SHOP), start)
            .unwrap()
            > kept
    );
}

#[test]
fn what_is_not_a_place_or_a_size_is_refused_and_limits_hold() {
    let (world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    for bad in [
        blip_at([f32::NAN, 0.0, 0.0]),
        blip_at([1.0e6, 0.0, 0.0]),
        NewBlip {
            scale: 0.0,
            ..blip_at(SHOP)
        },
        NewBlip {
            radius: Some(0.5),
            ..blip_at(SHOP)
        },
    ] {
        assert_eq!(
            marks.add_blip(&world, "shops", bad, now),
            Err(Problem::State)
        );
    }
    for bad in [
        NewMarker {
            radius: 0.1,
            ..marker_at(SHOP)
        },
        NewMarker {
            height: 101.0,
            ..marker_at(SHOP)
        },
        NewMarker {
            alpha: 1.5,
            ..marker_at(SHOP)
        },
    ] {
        assert_eq!(marks.add_marker("shops", bad), Err(Problem::State));
    }
    // A radius only for an area.
    let point = marks.add_blip(&world, "shops", blip_at(SHOP), now).unwrap();
    assert_eq!(
        marks.set_blip(&world, "shops", point, BlipChange::Radius(50.0), now),
        Err(Problem::State)
    );
    let area = marks
        .add_blip(
            &world,
            "shops",
            NewBlip {
                radius: Some(80.0),
                ..blip_at(SHOP)
            },
            now,
        )
        .unwrap();
    marks
        .set_blip(&world, "shops", area, BlipChange::Radius(50.0), now)
        .unwrap();
    assert_eq!(marks.blip(area).unwrap().radius, Some(50.0));
    // A resource's limit, then the server's.
    for _ in 2..MAX_PER_RESOURCE {
        marks.add_blip(&world, "shops", blip_at(SHOP), now).unwrap();
    }
    assert_eq!(
        marks.add_blip(&world, "shops", blip_at(SHOP), now),
        Err(Problem::Limit)
    );
    for n in 1..MAX_BLIPS / MAX_PER_RESOURCE {
        for _ in 0..MAX_PER_RESOURCE {
            marks
                .add_blip(&world, &format!("r{n}"), blip_at(SHOP), now)
                .unwrap();
        }
    }
    assert_eq!(
        marks.add_blip(&world, "late", blip_at(SHOP), now),
        Err(Problem::Limit)
    );
}

#[test]
fn many_marks_are_sent_in_packets_that_fit() {
    let (mut world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    for _ in 0..MAX_PER_RESOURCE {
        marks.add_blip(&world, "shops", blip_at(SHOP), now).unwrap();
    }
    marks.ready(&world, one);
    let sends = marks.take_sends();
    assert_eq!(sends.len(), MAX_PER_RESOURCE.div_ceil(marks::MAX_MARKS));
    for (_, order) in sends {
        romevi_session::packet::ToClient::Order(order)
            .encode()
            .unwrap();
    }
}

#[test]
fn a_blip_s_label_and_colour_reach_the_games_and_a_change_is_put_again() {
    let (mut world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    marks.ready(&world, one);
    let named = NewBlip {
        label: Some("Safe zone: South side".into()),
        colour: Some(YELLOW),
        ..blip_at(SHOP)
    };
    let zone = marks.add_blip(&world, "zones", named, now).unwrap();
    let given = marks.take_sends();
    let [(_, Order::BlipPut(put))] = given.as_slice() else {
        panic!("one put: {given:?}");
    };
    assert_eq!(put.blips[0].label.as_deref(), Some("Safe zone: South side"));
    assert_eq!(put.blips[0].colour, Some(YELLOW));
    // A change of either is put again; none takes it back.
    for change in [
        BlipChange::Label(Some("Bank".into())),
        BlipChange::Colour(None),
        BlipChange::Label(None),
    ] {
        marks.set_blip(&world, "zones", zone, change, now).unwrap();
        assert_eq!(sent(&mut marks), [format!("put 1: {zone}")]);
    }
    let blip = marks.blip(zone).unwrap();
    assert_eq!((blip.label.clone(), blip.colour), (None, None));
    // A label that is empty, too long or has a control character is refused.
    for bad in ["", &"x".repeat(marks::MAX_LABEL + 1), "two\nlines"] {
        let change = BlipChange::Label(Some(bad.to_owned()));
        assert_eq!(
            marks.set_blip(&world, "zones", zone, change, now),
            Err(Problem::State)
        );
        let new = NewBlip {
            label: Some(bad.to_owned()),
            ..blip_at(SHOP)
        };
        assert_eq!(
            marks.add_blip(&world, "zones", new, now),
            Err(Problem::State)
        );
    }
    let longest = "x".repeat(marks::MAX_LABEL);
    let change = BlipChange::Label(Some(longest));
    assert_eq!(marks.set_blip(&world, "zones", zone, change, now), Ok(()));
}

#[test]
fn a_blip_seen_at_every_zoom_reaches_the_games_and_a_change_is_put_again() {
    let (mut world, mut marks, now) = (World::default(), Marks::default(), Instant::now());
    let one = world.join(1, SHOP);
    marks.ready(&world, one);
    let far = NewBlip {
        every_zoom: true,
        ..blip_at(SHOP)
    };
    let shop = marks.add_blip(&world, "shops", far, now).unwrap();
    let given = marks.take_sends();
    let [(_, Order::BlipPut(put))] = given.as_slice() else {
        panic!("one put: {given:?}");
    };
    assert!(put.blips[0].every_zoom);
    let change = BlipChange::EveryZoom(false);
    marks.set_blip(&world, "shops", shop, change, now).unwrap();
    assert_eq!(sent(&mut marks), [format!("put 1: {shop}")]);
    assert!(!marks.blip(shop).unwrap().every_zoom);
}

/// How far a van drives each [`MAINTAIN_EVERY`] in the distance tests, in metres (20 m/s).
const DRIVE_STEP: f32 = 2.0;

/// A van at the shop with a blip that follows it, and a game whose player is `off` metres west
/// of it (no place: `None`), given the blip.
fn van_watched(off: Option<f32>, start: Instant) -> (World, Marks, EntityId, PlayerId) {
    let (mut world, mut marks) = (World::default(), Marks::default());
    let watcher = world.join(1, SHOP);
    let seen = off.map(|off| [SHOP[0] - off, SHOP[1], SHOP[2]]);
    world.players.get_mut(&watcher).unwrap().position = seen;
    let van = EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + 41).unwrap();
    world.entities.insert(van, (SHOP, 0));
    marks.ready(&world, watcher);
    let mut new = blip_at(SHOP);
    new.target = Some(Target::Entity(van));
    marks.add_blip(&world, "radar", new, start).unwrap();
    marks.take_sends();
    (world, marks, van, watcher)
}

/// The maintenance's turns `ticks`, one [`MAINTAIN_EVERY`] apart from `start`, with the van
/// driving east while `driving` says so: the turns a `blipMove` was sent at, with the place.
fn turns_told(
    world: &mut World,
    marks: &mut Marks,
    van: EntityId,
    ticks: std::ops::RangeInclusive<u32>,
    driving: impl Fn(u32) -> bool,
    start: Instant,
) -> Vec<(u32, f32)> {
    let mut told = Vec::new();
    for tick in ticks {
        let (mut at, bucket) = world.entities[&van];
        if driving(tick) {
            at[0] += DRIVE_STEP;
        }
        world.entities.insert(van, (at, bucket));
        marks.maintain(world, start + MAINTAIN_EVERY * tick);
        for (_, order) in marks.take_sends() {
            if let Order::BlipMove(moved) = order {
                told.extend(moved.blips.iter().map(|(_, place)| (tick, place[0])));
            }
        }
    }
    told
}

/// The maintenance's turns in a second.
const TICKS_PER_SECOND: u32 = 10;

fn ticks(told: &[(u32, f32)]) -> Vec<u32> {
    told.iter().map(|(tick, _)| *tick).collect()
}

#[test]
fn a_game_far_from_a_blip_s_target_is_told_where_it_is_every_second() {
    let start = Instant::now();
    let (mut world, mut marks, van, _) = van_watched(Some(500.0), start);
    let told = turns_told(&mut world, &mut marks, van, 1..=50, |_| true, start);
    assert_eq!(ticks(&told), [10, 20, 30, 40, 50]);
}

#[test]
fn a_game_whose_place_is_unknown_is_told_every_second() {
    let start = Instant::now();
    let (mut world, mut marks, van, _) = van_watched(None, start);
    let told = turns_told(&mut world, &mut marks, van, 1..=30, |_| true, start);
    assert_eq!(ticks(&told), [10, 20, 30]);
}

#[test]
fn a_game_more_than_a_kilometre_away_is_told_every_five_seconds() {
    let start = Instant::now();
    let (mut world, mut marks, van, _) = van_watched(Some(1500.0), start);
    let told = turns_told(&mut world, &mut marks, van, 1..=110, |_| true, start);
    let every = (MOVE_DISTANT_EVERY.as_millis() / MAINTAIN_EVERY.as_millis()) as u32;
    assert_eq!(ticks(&told), [10, 10 + every, 10 + 2 * every]);
}

#[test]
fn a_target_that_stops_is_told_to_a_distant_game_at_its_next_turn() {
    let start = Instant::now();
    let (mut world, mut marks, van, _) = van_watched(Some(1500.0), start);
    // It drives for two seconds and stands: the second second's place is held back, then told.
    let stops = 2 * TICKS_PER_SECOND;
    let told = turns_told(
        &mut world,
        &mut marks,
        van,
        1..=100,
        |tick| tick <= stops,
        start,
    );
    let stood = SHOP[0] + DRIVE_STEP * stops as f32;
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(told[0].0, TICKS_PER_SECOND);
    assert_eq!(told[1], (TICKS_PER_SECOND * 6, stood));
}

#[test]
fn a_distant_game_that_comes_within_a_kilometre_is_told_at_the_next_second() {
    let start = Instant::now();
    let (mut world, mut marks, van, watcher) = van_watched(Some(1500.0), start);
    let told = turns_told(&mut world, &mut marks, van, 1..=15, |_| true, start);
    assert_eq!(ticks(&told), [10]);
    world.at(watcher, [SHOP[0] - 800.0, SHOP[1], SHOP[2]]);
    let told = turns_told(&mut world, &mut marks, van, 16..=30, |_| true, start);
    assert_eq!(ticks(&told), [20, 30]);
}

#[test]
fn a_distant_game_held_back_is_told_once_it_comes_close_while_the_target_stands() {
    let start = Instant::now();
    let (mut world, mut marks, van, watcher) = van_watched(Some(1500.0), start);
    let stops = 2 * TICKS_PER_SECOND;
    let driving = |tick| tick <= stops;
    let told = turns_told(&mut world, &mut marks, van, 1..=25, driving, start);
    assert_eq!(ticks(&told), [10]);
    world.at(watcher, [SHOP[0] - 800.0, SHOP[1], SHOP[2]]);
    let told = turns_told(&mut world, &mut marks, van, 26..=40, driving, start);
    assert_eq!(told, [(30, SHOP[0] + DRIVE_STEP * stops as f32)]);
}

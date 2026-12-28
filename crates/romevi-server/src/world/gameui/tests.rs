// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry against a world of its own: no server, no game, no clock but the one passed in.

use super::faces::Whom;
use super::registry::Fired;
use super::*;
use romevi_session::entity::Kind;
use romevi_session::gameui::{self as wire, Closed, Row, Support, Target};
use romevi_session::packet::ToClient;
use std::collections::BTreeMap;
use std::time::Instant;

#[derive(Default)]
struct World {
    players: BTreeMap<u64, PlayerView>,
    entities: BTreeMap<u32, EntityView>,
    /// The kind and model of those that are not vehicles of model 5.
    kinds: BTreeMap<u32, (Kind, u64)>,
}

impl View for World {
    fn player(&self, id: u64) -> Option<PlayerView> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: u32) -> Option<EntityView> {
        self.entities.get(&id).copied()
    }
    fn near(&self, at: [f32; 3], radius: f32, bucket: u32) -> Vec<Nearby> {
        let near = |seen: &EntityView| {
            seen.bucket == bucket && super::view::distance(at, seen.position) <= radius
        };
        self.entities
            .iter()
            .filter(|(_, seen)| near(seen))
            .map(|(id, seen)| {
                let (kind, model) = self.kinds.get(id).copied().unwrap_or((Kind::Vehicle, 5));
                Nearby {
                    id: *id,
                    kind,
                    model,
                    seen: *seen,
                }
            })
            .collect()
    }
    fn players(&self) -> Vec<u64> {
        self.players.keys().copied().collect()
    }
}

mod options;

const ENTITY: u32 = 1 << 20;

fn standing(at: [f32; 3]) -> PlayerView {
    PlayerView {
        position: Some(at),
        heading: 0.0,
        alive: true,
        spawned: true,
        bucket: 0,
        in_vehicle: false,
    }
}

fn world() -> World {
    let mut world = World::default();
    world.players.insert(1, standing([0.0, 0.0, 0.0]));
    world.players.insert(2, standing([100.0, 0.0, 0.0]));
    world.entities.insert(
        ENTITY,
        EntityView {
            position: [3.0, 0.0, 0.0],
            rotation: [0.0; 3],
            bucket: 0,
        },
    );
    world
}

fn option(key: u32, label: &str) -> Choice {
    Choice {
        key,
        name: format!("option{key}"),
        label: label.into(),
        description: String::new(),
        hold: 0,
        radius: 1.5,
        enabled: true,
        visible_to: None,
        on_foot: true,
        asks: false,
    }
}

fn spec(target: Target) -> Spec {
    Spec {
        on: On::One(target),
        label: "Interact".into(),
        titled: false,
        options: vec![option(1, "Buy a coffee")],
        enabled: true,
        visible_to: None,
        bucket: None,
        facing: true,
    }
}

const LIMITS: (usize, usize) = (DEFAULT_LIMIT, DEFAULT_RESOURCE_LIMIT);

fn at(x: f32) -> Target {
    Target::Position([x, 0.0, 0.0])
}

/// The ids each player's game was told to show and to take away.
fn streamed(registry: &mut Registry) -> BTreeMap<u64, (Vec<u32>, Vec<u32>)> {
    let mut out: BTreeMap<u64, (Vec<u32>, Vec<u32>)> = BTreeMap::new();
    for (player, packet) in registry.take_out() {
        if let ToClient::UiInteractions { set, remove, .. } = packet {
            let entry = out.entry(player).or_default();
            entry.0.extend(set.iter().map(|i| i.id));
            entry.1.extend(remove);
        }
    }
    out
}

fn row(label: &str) -> Row {
    Row {
        label: label.into(),
        ..Row::default()
    }
}

#[test]
fn an_interaction_is_streamed_to_a_player_near_it_and_not_to_one_far_off() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let id = registry.create("cafe", spec(at(1.0)), LIMITS).unwrap();
    registry.maintain(&world, now);
    let sent = streamed(&mut registry);
    assert_eq!(sent.get(&1), Some(&(vec![id], vec![])));
    assert!(!sent.contains_key(&2));
    // Nothing changed: nothing is sent again.
    registry.maintain(&world, now);
    assert!(streamed(&mut registry).is_empty());
    // A change is sent again; a deletion is taken away.
    let mut changed = spec(at(1.0));
    changed.options[0].label = "Buy a tea".into();
    assert!(registry.update("cafe", id, changed));
    registry.maintain(&world, now);
    assert_eq!(streamed(&mut registry).get(&1), Some(&(vec![id], vec![])));
    assert!(registry.delete("cafe", id));
    registry.maintain(&world, now);
    assert_eq!(streamed(&mut registry).get(&1), Some(&(vec![], vec![id])));
}

#[test]
fn only_the_nearest_are_sent() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let ids: Vec<u32> = (0..70)
        .map(|i| {
            registry
                .create("cafe", spec(at(i as f32 * 0.5)), LIMITS)
                .unwrap()
        })
        .collect();
    registry.maintain(&world, now);
    let sent = streamed(&mut registry);
    let (set, _) = sent.get(&1).unwrap();
    assert_eq!(set.len(), wire::MAX_SENT_INTERACTIONS);
    assert!(set.contains(&ids[0]));
    assert!(!set.contains(&ids[69]));
}

#[test]
fn who_sees_it_follows_visible_to_buckets_enabled_and_vehicles() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    world.players.insert(3, standing([0.0, 1.0, 0.0]));
    let mut only_three = spec(at(1.0));
    only_three.visible_to = Some([3].into());
    let a = registry.create("cafe", only_three, LIMITS).unwrap();
    let mut in_zero = spec(at(1.0));
    in_zero.bucket = Some(0);
    let b = registry.create("cafe", in_zero, LIMITS).unwrap();
    assert!(registry.enable_for("cafe", b, 3, Some(false)));
    registry.maintain(&world, now);
    let sent = streamed(&mut registry);
    assert_eq!(sent.get(&1).unwrap().0, vec![b]);
    assert_eq!(sent.get(&3).unwrap().0, vec![a]);
    // Another bucket, or in a vehicle: taken away.
    world.players.get_mut(&1).unwrap().bucket = 5;
    world.players.get_mut(&3).unwrap().in_vehicle = true;
    registry.maintain(&world, now);
    let sent = streamed(&mut registry);
    assert_eq!(sent.get(&1).unwrap().1, vec![b]);
    assert_eq!(sent.get(&3).unwrap().1, vec![a]);
    // Disabled for everyone: not shown.
    let mut off = spec(at(1.0));
    off.enabled = false;
    registry.create("cafe", off, LIMITS).unwrap();
    world.players.get_mut(&1).unwrap().bucket = 0;
    registry.maintain(&world, now);
    assert_eq!(streamed(&mut registry).get(&1).unwrap().0, vec![b]);
}

#[test]
fn a_use_counts_once_and_only_when_the_server_agrees() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut cafe = spec(at(1.0));
    cafe.bucket = Some(0);
    let id = registry.create("cafe", cafe, LIMITS).unwrap();
    assert!(registry.used(&world, now, 1, (id, None)));
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Used {
            key: (id, Whom::Own, 1),
            player: 1,
            at: [1.0, 0.0, 0.0],
            asks: false,
        }]
    );
    // Too soon after the last.
    assert!(!registry.used(&world, now + Duration::from_millis(100), 1, (id, None)));
    assert!(registry.used(&world, now + Duration::from_millis(300), 1, (id, None)));
    registry.take_fired();
    // Too far (radius 1.5 and the slack of 2 m), unknown, dead, not spawned, disabled.
    assert!(!registry.used(&world, now + Duration::from_secs(1), 2, (id, None)));
    assert!(!registry.used(&world, now + Duration::from_secs(1), 1, (999, None)));
    let later = now + Duration::from_secs(5);
    world.players.get_mut(&1).unwrap().alive = false;
    assert!(!registry.used(&world, later, 1, (id, None)));
    world.players.get_mut(&1).unwrap().alive = true;
    world.players.get_mut(&1).unwrap().spawned = false;
    assert!(!registry.used(&world, later, 1, (id, None)));
    world.players.get_mut(&1).unwrap().spawned = true;
    registry.enable_for("cafe", id, 1, Some(false));
    assert!(!registry.used(&world, later, 1, (id, None)));
    registry.enable_for("cafe", id, 1, None);
    world.players.get_mut(&1).unwrap().bucket = 2;
    assert!(!registry.used(&world, later, 1, (id, None)));
    world.players.get_mut(&1).unwrap().bucket = 0;
    assert!(registry.take_fired().is_empty());
    assert_eq!(registry.take_refused(), 7);
    assert!(registry.used(&world, later, 1, (id, None)));
}

#[test]
fn a_hold_sets_the_shortest_time_between_uses() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut held = spec(at(1.0));
    held.options[0].hold = 1500;
    let id = registry.create("cafe", held, LIMITS).unwrap();
    assert!(registry.used(&world, now, 1, (id, None)));
    assert!(!registry.used(&world, now + Duration::from_millis(1000), 1, (id, None)));
    assert!(registry.used(&world, now + Duration::from_millis(1500), 1, (id, None)));
}

#[test]
fn an_interaction_on_an_entity_follows_it_and_goes_with_it() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let id = registry
        .create(
            "cafe",
            spec(Target::Entity {
                id: ENTITY,
                offset: [-2.0, 0.0, 0.0],
            }),
            LIMITS,
        )
        .unwrap();
    assert_eq!(registry.position_of(&world, id), Some([1.0, 0.0, 0.0]));
    assert!(registry.used(&world, now, 1, (id, None)));
    // In another bucket than the player: not theirs to use.
    world.entities.get_mut(&ENTITY).unwrap().bucket = 4;
    assert!(!registry.used(&world, now + Duration::from_secs(1), 1, (id, None)));
    world.entities.remove(&ENTITY);
    registry.maintain(&world, now);
    assert!(!registry.exists(id, None));
}

#[test]
fn the_limits_hold_and_a_stopped_resource_takes_its_interactions() {
    let mut registry = Registry::default();
    registry.create("a", spec(at(1.0)), (3, 2)).unwrap();
    registry.create("a", spec(at(1.0)), (3, 2)).unwrap();
    assert_eq!(registry.create("a", spec(at(1.0)), (3, 2)), Err("limit"));
    let b = registry.create("b", spec(at(1.0)), (3, 2)).unwrap();
    assert_eq!(registry.create("c", spec(at(1.0)), (3, 2)), Err("limit"));
    // Another resource's is not this one's to change.
    assert!(!registry.delete("a", b));
    registry.stopped("a");
    assert!(registry.exists(b, Some("b")));
    registry.create("c", spec(at(1.0)), (3, 2)).unwrap();
}

#[test]
fn words_and_numbers_are_kept_in_their_ranges() {
    let mut registry = Registry::default();
    let mut wild = spec(at(1.0));
    wild.options[0].label = format!("Buy\n{}", "x".repeat(100));
    wild.options[0].hold = 50;
    wild.options[0].radius = 99.0;
    let id = registry.create("a", wild, LIMITS).unwrap();
    let entry = registry.interactions.get(&id).unwrap();
    assert_eq!(entry.spec.options[0].label.len(), wire::MAX_LABEL);
    assert!(!entry.spec.options[0].label.contains('\n'));
    assert_eq!(entry.spec.options[0].hold, wire::MIN_HOLD);
    assert_eq!(entry.spec.options[0].radius, wire::MAX_RADIUS);
}

fn open(registry: &mut Registry, world: &World, player: u64, menu: u32) -> u32 {
    registry
        .open_menu(
            world,
            "cafe",
            player,
            menu,
            "Bean Machine",
            vec![
                row("Espresso"),
                Row {
                    disabled: true,
                    ..row("Beans")
                },
                row("Latte"),
            ],
            0,
            None,
        )
        .unwrap()
}

#[test]
fn a_menu_reports_only_its_current_rows() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let serial = open(&mut registry, &world, 1, 10);
    assert!(matches!(
        registry.take_out().as_slice(),
        [(1, ToClient::UiMenu(menu))] if menu.serial == serial && menu.rows.len() == 3
    ));
    assert!(registry.selected(1, serial, 0));
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Selected {
            menu: 10,
            player: 1,
            row: 0
        }]
    );
    // A disabled row, a row out of range, an old serial, another player: nothing.
    assert!(!registry.selected(1, serial, 1));
    assert!(!registry.selected(1, serial, 3));
    assert!(!registry.selected(1, serial + 1, 0));
    assert!(!registry.selected(2, serial, 0));
    // New rows: a new serial, the old one is void.
    assert!(registry.menu_rows(1, 10, vec![row("Tea")]));
    let ToClient::UiMenuRows {
        serial: new,
        before,
        ..
    } = registry.take_out().pop().unwrap().1
    else {
        panic!("rows were not sent");
    };
    assert_eq!(before, serial);
    assert!(!registry.selected(1, serial, 0));
    assert!(registry.selected(1, new, 0));
    assert!(!registry.selected(1, new, 1));
    assert_eq!(registry.menu_players(10), vec![1]);
    assert_eq!(registry.menu_of(1), Some(("cafe", 10)));
    let _ = now;
}

#[test]
fn one_menu_a_player_and_every_way_it_closes() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    open(&mut registry, &world, 1, 10);
    open(&mut registry, &world, 1, 11);
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Closed {
            menu: 10,
            player: 1,
            reason: "replaced"
        }]
    );
    // The game's back.
    let serial = open(&mut registry, &world, 1, 12);
    registry.take_fired();
    assert!(registry.game_closed(1, serial, Closed::Back));
    assert!(!registry.game_closed(1, serial, Closed::Back));
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Closed {
            menu: 12,
            player: 1,
            reason: "back"
        }]
    );
    // The script, for everyone.
    open(&mut registry, &world, 1, 13);
    world.players.get_mut(&2).unwrap().position = Some([0.0, 0.0, 0.0]);
    open(&mut registry, &world, 2, 13);
    assert!(registry.close_menu(None, 13, "script"));
    assert_eq!(registry.take_fired().len(), 2);
    assert!(registry.menu_players(13).is_empty());
    // Death, too far from where it hangs, leaving.
    open(&mut registry, &world, 1, 14);
    world.players.get_mut(&1).unwrap().alive = false;
    registry.maintain(&world, now);
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Closed {
            menu: 14,
            player: 1,
            reason: "died"
        }]
    );
    world.players.get_mut(&1).unwrap().alive = true;
    registry
        .open_menu(
            &world,
            "cafe",
            1,
            15,
            "",
            vec![row("A")],
            0,
            Some(Anchor::Entity(ENTITY)),
        )
        .unwrap();
    registry.maintain(&world, now);
    assert!(registry.take_fired().is_empty());
    world.players.get_mut(&1).unwrap().position = Some([20.0, 0.0, 0.0]);
    registry.maintain(&world, now);
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Closed {
            menu: 15,
            player: 1,
            reason: "too-far"
        }]
    );
    open(&mut registry, &world, 2, 16);
    world.players.remove(&2);
    registry.maintain(&world, now);
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Closed {
            menu: 16,
            player: 2,
            reason: "left"
        }]
    );
}

#[test]
fn a_menu_is_refused_when_the_player_cannot_have_it() {
    let (mut world, mut registry) = (world(), Registry::default());
    let refused = |registry: &mut Registry, world: &World, player: u64, at: Option<Anchor>| {
        registry
            .open_menu(world, "cafe", player, 1, "", vec![row("A")], 0, at)
            .unwrap_err()
    };
    assert_eq!(refused(&mut registry, &world, 9, None), "gone");
    assert_eq!(
        refused(&mut registry, &world, 2, Some(Anchor::Entity(ENTITY))),
        "too-far"
    );
    assert_eq!(
        refused(&mut registry, &world, 1, Some(Anchor::Interaction(77))),
        "gone"
    );
    world.players.get_mut(&1).unwrap().alive = false;
    assert_eq!(refused(&mut registry, &world, 1, None), "dead");
    world.players.get_mut(&1).unwrap().spawned = false;
    assert_eq!(refused(&mut registry, &world, 1, None), "not-spawned");
    registry.support(
        2,
        Support {
            menu: false,
            ..Support::ALL
        },
    );
    assert_eq!(refused(&mut registry, &world, 2, None), "unsupported");
}

#[test]
fn highlights_are_held_to_five_a_second() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let serial = open(&mut registry, &world, 1, 10);
    let counted = (0..8)
        .filter(|_| registry.highlighted(now, 1, serial, 2))
        .count();
    assert_eq!(counted, HIGHLIGHTS_PER_SECOND);
    assert!(registry.highlighted(now + Duration::from_secs(1), 1, serial, 2));
    assert!(!registry.highlighted(now + Duration::from_secs(5), 1, serial, 9));
}

#[test]
fn a_dialog_is_answered_once_with_a_choice_it_had() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let choices = ["Yes".to_owned(), "No".to_owned()];
    let id = registry
        .ask(&world, now, "garage", 1, "Garage", "Sell?", &choices, None)
        .unwrap();
    assert!(!registry.answered(1, id, Some(3)));
    assert!(!registry.answered(2, id, Some(1)));
    assert!(registry.answered(1, id, Some(2)));
    assert!(!registry.answered(1, id, Some(2)));
    assert_eq!(
        registry.take_fired(),
        vec![Fired::Answered {
            id,
            player: 1,
            choice: Some(2),
            left: false
        }]
    );
    // Replaced by another, timed out, the player left.
    let first = registry
        .ask(&world, now, "garage", 1, "", "One?", &choices, None)
        .unwrap();
    let second = registry
        .ask(
            &world,
            now,
            "garage",
            1,
            "",
            "Two?",
            &choices,
            Some(Duration::from_secs(5)),
        )
        .unwrap();
    registry.maintain(&world, now + Duration::from_secs(5));
    let third = registry
        .ask(&world, now, "garage", 1, "", "Three?", &choices, None)
        .unwrap();
    world.players.remove(&1);
    registry.maintain(&world, now);
    let answers: Vec<(u32, Option<u32>, bool)> = registry
        .take_fired()
        .into_iter()
        .filter_map(|fired| match fired {
            Fired::Answered {
                id, choice, left, ..
            } => Some((id, choice, left)),
            _ => None,
        })
        .collect();
    assert_eq!(
        answers,
        vec![
            (first, None, false),
            (second, None, false),
            (third, None, true)
        ]
    );
    assert!(registry.ask(&world, now, "garage", 1, "", "", &choices, None) == Err("gone"));
}

#[test]
fn a_dialog_and_a_menu_share_the_games_list() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    open(&mut registry, &world, 1, 10);
    let id = registry
        .ask(&world, now, "garage", 1, "", "Sell?", &["Yes".into()], None)
        .unwrap();
    open(&mut registry, &world, 1, 11);
    assert_eq!(
        registry.take_fired(),
        vec![
            Fired::Closed {
                menu: 10,
                player: 1,
                reason: "replaced"
            },
            Fired::Answered {
                id,
                player: 1,
                choice: None,
                left: false
            }
        ]
    );
}

#[test]
fn notices_are_cleaned_and_held_to_ten_a_second() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let long = format!("Hello\n{}", "é".repeat(195));
    assert_eq!(
        registry.notify(&world, now, 1, "toast", "", &long, Some(99_999)),
        Ok(())
    );
    let Some((1, ToClient::UiNotice { text, ms, .. })) = registry.take_out().pop() else {
        panic!("no notice was sent");
    };
    assert_eq!(text, format!("Hello~n~{}", "é".repeat(195)), "whole");
    assert_eq!(ms, Some(wire::MAX_NOTICE_MS));
    for _ in 1..NOTICES_PER_SECOND {
        registry
            .notify(&world, now, 1, "toast", "", "hi", None)
            .unwrap();
    }
    assert_eq!(
        registry.notify(&world, now, 1, "toast", "", "hi", None),
        Err("limit")
    );
    assert_eq!(
        registry.notify(
            &world,
            now + Duration::from_secs(1),
            1,
            "toast",
            "",
            "hi",
            None
        ),
        Ok(())
    );
    assert_eq!(
        registry.notify(&world, now, 9, "toast", "", "hi", None),
        Err("gone")
    );
    registry.support(
        2,
        Support {
            notices: false,
            objective: false,
            ..Support::ALL
        },
    );
    assert_eq!(
        registry.notify(&world, now, 2, "toast", "", "hi", None),
        Err("unsupported")
    );
    assert_eq!(
        registry.objective(&world, 2, Some("Go")),
        Err("unsupported")
    );
    assert_eq!(registry.objective(&world, 1, Some("Go")), Ok(()));
}

#[test]
fn a_stopped_resource_takes_its_menus_and_dialogs_without_a_word() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    open(&mut registry, &world, 1, 10);
    registry
        .ask(&world, now, "cafe", 2, "", "?", &["Yes".into()], None)
        .unwrap();
    registry.take_out();
    registry.stopped("cafe");
    assert!(registry.take_fired().is_empty());
    let closes = registry.take_out();
    assert_eq!(closes.len(), 2);
    assert!(registry.menu_of(1).is_none());
}

#[test]
fn a_game_that_cannot_show_interactions_is_sent_none() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    registry.create("cafe", spec(at(1.0)), LIMITS).unwrap();
    registry.support(
        1,
        Support {
            interactions: false,
            ..Support::ALL
        },
    );
    registry.maintain(&world, now);
    assert!(streamed(&mut registry).is_empty());
}

#[test]
fn an_offset_turns_with_what_it_is_on() {
    let mut world = world();
    let offset = [0.0, 2.0, 1.0];
    let near = |a: [f32; 3], b: [f32; 3]| super::view::distance(a, b) < 0.001;
    // An entity facing west (90 degrees), 3 m east of the world's centre: its front is west.
    world.entities.get_mut(&ENTITY).unwrap().rotation = [0.0, 0.0, 90.0];
    let on_entity = Target::Entity { id: ENTITY, offset };
    let mut registry = Registry::default();
    let id = registry.create("cafe", spec(on_entity), LIMITS).unwrap();
    let at = registry.position_of(&world, id).unwrap();
    assert!(near(at, [1.0, 0.0, 1.0]), "{at:?}");
    // Nose up, its front is the sky and its roof points back.
    let up = super::view::turned(offset, [90.0, 0.0, 0.0]);
    assert!(near(up, [0.0, -1.0, 2.0]), "{up:?}");
    // On its right side, its roof points right.
    let side = super::view::turned([0.0, 0.0, 1.0], [0.0, 90.0, 0.0]);
    assert!(near(side, [1.0, 0.0, 0.0]), "{side:?}");
    world.players.get_mut(&1).unwrap().heading = 180.0;
    let on_player = Target::Player { id: 1, offset };
    let id = registry.create("cafe", spec(on_player), LIMITS).unwrap();
    let at = registry.position_of(&world, id).unwrap();
    assert!(near(at, [0.0, -2.0, 1.0]), "{at:?}");
}

#[test]
fn an_interaction_on_a_model_goes_to_every_game_and_counts_where_the_player_is() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let model = Target::Model {
        model: 7,
        offset: [0.0; 3],
    };
    let id = registry.create("bank", spec(model), LIMITS).unwrap();
    registry.maintain(&world, now);
    let sent = streamed(&mut registry);
    assert_eq!(sent.get(&1), Some(&(vec![id], vec![])));
    assert_eq!(sent.get(&2), Some(&(vec![id], vec![])));
    let place = [101.0, 0.0, 0.0];
    let not_a_place = [f32::NAN, 0.0, 0.0];
    assert!(!registry.used(&world, now, 1, (id, Some(place))));
    assert!(!registry.used(&world, now, 2, (id, None)));
    assert!(!registry.used(&world, now, 2, (id, Some(not_a_place))));
    assert!(registry.used(&world, now, 2, (id, Some(place))));
    let used = Fired::Used {
        key: (id, Whom::Own, 1),
        player: 2,
        at: place,
        asks: false,
    };
    assert_eq!(registry.take_fired(), vec![used]);
}

#[test]
fn a_player_s_own_words_reach_their_game_alone() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    world.players.insert(3, standing([0.0, 1.0, 0.0]));
    let id = registry.create("cafe", spec(at(1.0)), LIMITS).unwrap();
    registry.maintain(&world, now);
    registry.take_out();
    let labels = |registry: &mut Registry| {
        registry.maintain(&world, now);
        let mut labels = Vec::new();
        for (player, packet) in registry.take_out() {
            if let ToClient::UiInteractions { set, .. } = packet {
                labels.extend(set.into_iter().map(|item| (player, item.label)));
            }
        }
        labels
    };
    assert!(registry.label_for("cafe", id, 3, Some("Sold out")));
    assert!(!registry.label_for("bank", id, 3, Some("Rob")));
    assert_eq!(labels(&mut registry), [(3, "Sold out".to_owned())]);
    // The same again changes nothing; none gives the interaction's own back.
    assert!(registry.label_for("cafe", id, 3, Some("Sold out")));
    assert!(labels(&mut registry).is_empty());
    assert!(registry.label_for("cafe", id, 3, None));
    assert_eq!(labels(&mut registry), [(3, "Buy a coffee".to_owned())]);
}

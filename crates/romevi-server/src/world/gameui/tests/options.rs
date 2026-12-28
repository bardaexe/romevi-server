// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Several options at one interaction, the questions about them, and interactions on many things.

use super::*;
use std::collections::BTreeSet;

/// What each player's game has of the interactions, as the packets tell it.
#[derive(Default)]
struct Games(BTreeMap<u64, BTreeMap<u32, wire::Interaction>>);

impl Games {
    fn step(&mut self, registry: &mut Registry, world: &World, now: Instant) {
        registry.maintain(world, now);
        for (player, packet) in registry.take_out() {
            if let ToClient::UiInteractions { set, remove } = packet {
                let game = self.0.entry(player).or_default();
                game.retain(|id, _| !remove.contains(id));
                game.extend(set.into_iter().map(|item| (item.id, item)));
            }
        }
    }

    fn labels(&self, player: u64) -> Vec<&str> {
        self.0.get(&player).map_or_else(Vec::new, |game| {
            game.values().map(|item| item.label.as_str()).collect()
        })
    }

    fn only(&self, player: u64) -> &wire::Interaction {
        let game = &self.0[&player];
        assert_eq!(game.len(), 1, "{game:?}");
        game.values().next().unwrap()
    }
}

fn asking(key: u32, label: &str) -> Choice {
    Choice {
        asks: true,
        ..option(key, label)
    }
}

fn counter(options: Vec<Choice>) -> Spec {
    Spec {
        options,
        ..spec(at(1.0))
    }
}

fn menu(registry: &mut Registry) -> wire::Menu {
    registry
        .take_out()
        .into_iter()
        .find_map(|(_, packet)| match packet {
            ToClient::UiMenu(menu) => Some(menu),
            _ => None,
        })
        .expect("a list was opened")
}

#[test]
fn several_options_are_one_prompt_that_opens_the_list_and_a_row_is_a_use() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let options = vec![option(1, "Buy a coffee"), option(2, "Talk")];
    let id = registry.create("cafe", counter(options), LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    let prompt = games.only(1).clone();
    assert_eq!(prompt.label, "Interact");
    assert_ne!(prompt.id, id);
    assert!(registry.used(&world, now, 1, (prompt.id, None)));
    assert!(registry.take_fired().is_empty());
    let list = menu(&mut registry);
    let labels: Vec<_> = list.rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, ["Buy a coffee", "Talk"]);
    assert!(!registry.selected(1, list.serial, 2));
    assert!(registry.selected(1, list.serial, 1));
    assert!(registry.take_fired().contains(&Fired::Used {
        key: (id, Whom::Own, 2),
        player: 1,
        at: [1.0, 0.0, 0.0],
        asks: false,
    }));
    // The list closed with the choice.
    assert!(registry.menu_of(1).is_none());
    assert!(!registry.selected(1, list.serial, 1));
}

#[test]
fn the_open_list_follows_what_is_open_to_the_player() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let three = || vec![option(1, "One"), option(2, "Two"), option(3, "Three")];
    let id = registry.create("cafe", counter(three()), LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    assert!(registry.used(&world, now, 1, (games.only(1).id, None)));
    let list = menu(&mut registry);
    assert!(registry.update("cafe", id, counter(three().split_off(1))));
    registry.maintain(&world, now);
    let rows = registry.take_out().into_iter().find_map(|(_, p)| match p {
        ToClient::UiMenuRows {
            serial,
            before,
            rows,
        } => Some((serial, before, rows.len())),
        _ => None,
    });
    let (serial, before, count) = rows.expect("new rows");
    assert_eq!((before, count), (list.serial, 2));
    // The first row is another option now.
    assert!(!registry.selected(1, before, 0));
    world.players.get_mut(&1).unwrap().position = Some([30.0, 0.0, 0.0]);
    registry.maintain(&world, now);
    assert!(registry.menu_of(1).is_none());
    assert!(!registry.selected(1, serial, 0));
}

#[test]
fn an_option_with_a_question_is_hidden_until_the_resource_says_yes() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let options = vec![option(1, "Buy"), asking(2, "Rob")];
    let id = registry.create("cafe", counter(options), LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    // Player 2 is far away: nothing is asked about them.
    let questions = registry.take_questions();
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].player, 1);
    let key = questions[0].key;
    assert_eq!(key, (id, Whom::Own, 2));
    assert_eq!(games.labels(1), ["Buy"]);
    registry.answer(1, key, Some(true), now);
    games.step(&mut registry, &world, now);
    assert_eq!(games.labels(1), ["Interact"]);
    // Not again before its time, then again; a no hides it.
    assert!(registry.take_questions().is_empty());
    let later = now + ASK_EVERY;
    games.step(&mut registry, &world, later);
    assert_eq!(registry.take_questions().len(), 1);
    registry.answer(1, key, Some(false), later);
    games.step(&mut registry, &world, later);
    assert_eq!(games.labels(1), ["Buy"]);
    // A script that knows better is heard at once.
    assert!(registry.ask_again("cafe", id, Some(1), None));
    games.step(&mut registry, &world, later);
    assert_eq!(registry.take_questions().len(), 1);
    // Gone from near it, the answer is forgotten.
    registry.answer(1, key, Some(true), later);
    world.players.get_mut(&1).unwrap().position = Some([20.0, 0.0, 0.0]);
    games.step(&mut registry, &world, later);
    assert_eq!(games.labels(1), ["Buy"]);
    world.players.get_mut(&1).unwrap().position = Some([0.0; 3]);
    games.step(&mut registry, &world, later);
    assert_eq!(games.labels(1), ["Buy"]);
}

#[test]
fn a_failing_question_counts_as_no_and_is_told_once() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    registry
        .create("cafe", counter(vec![asking(1, "Rob")]), LIMITS)
        .unwrap();
    registry.maintain(&world, now);
    let question = registry.take_questions().remove(0);
    assert!(!question.told);
    registry.answer(1, question.key, None, now);
    // Not each second: it failed.
    registry.maintain(&world, now + ASK_EVERY);
    assert!(registry.take_questions().is_empty());
    registry.maintain(&world, now + ASK_FAILED_EVERY);
    assert!(registry.take_questions()[0].told);
    assert!(!registry.used(&world, now, 1, (question.key.0, None)));
}

#[test]
fn what_waited_longest_is_asked_first() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let ids: Vec<u32> = (0..3)
        .map(|_| {
            let spec = counter(vec![asking(1, "Rob")]);
            registry.create("cafe", spec, LIMITS).unwrap()
        })
        .collect();
    registry.maintain(&world, now);
    let asked = registry.take_questions();
    // Only two were asked in the time there was.
    registry.answer(1, asked[1].key, Some(true), now + ASK_EVERY / 2);
    registry.answer(1, asked[0].key, Some(true), now);
    registry.maintain(&world, now + ASK_EVERY * 2);
    let order: Vec<u32> = registry.take_questions().iter().map(|q| q.key.0).collect();
    assert_eq!(order, [ids[2], ids[0], ids[1]]);
}

#[test]
fn every_vehicle_shows_it_on_the_nearest_and_a_use_names_which() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let place = |x: f32, bucket| EntityView {
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        bucket,
    };
    for index in 1..8 {
        let far = index as f32 * 0.2;
        world.entities.insert(ENTITY + index, place(far, 0));
    }
    world.entities.insert(ENTITY + 20, place(0.1, 3));
    world.entities.insert(ENTITY + 21, place(0.1, 0));
    world.kinds.insert(ENTITY + 21, (Kind::Ped, 9));
    let every = Spec {
        on: On::Every {
            kind: Every::Entity(Kind::Vehicle),
            offset: [0.0; 3],
        },
        ..spec(at(0.0))
    };
    let id = registry.create("garage", every, LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    let on = |games: &Games| -> BTreeSet<u32> {
        let targets = games.0[&1].values().map(|item| match item.target {
            Target::Entity { id, .. } => id,
            other => panic!("on {other:?}"),
        });
        targets.collect()
    };
    assert_eq!(on(&games), (1..5).map(|index| ENTITY + index).collect());
    let second = games.0[&1]
        .values()
        .find(|item| matches!(item.target, Target::Entity { id, .. } if id == ENTITY + 2))
        .unwrap();
    assert!(registry.used(&world, now, 1, (second.id, None)));
    assert!(matches!(
        registry.take_fired()[..],
        [Fired::Used { key: (used, Whom::Entity(on), 1), .. }] if used == id && on == ENTITY + 2
    ));
    // The interaction's own number is no prompt of anyone's.
    assert!(!registry.used(&world, now, 1, (id, None)));
    // Gone in this frame: a press on it is refused.
    let gone = second.id;
    world.entities.remove(&(ENTITY + 2));
    assert!(!registry.used(&world, now + Duration::from_secs(1), 1, (gone, None)));
}

#[test]
fn every_player_shows_it_on_the_others_only() {
    let (mut world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    world.players.insert(3, standing([1.0, 0.0, 0.0]));
    let every = Spec {
        on: On::Every {
            kind: Every::Player,
            offset: [0.0; 3],
        },
        ..spec(at(0.0))
    };
    registry.create("police", every, LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    let on = |player| games.only(player).target;
    let target = |id| Target::Player {
        id,
        offset: [0.0; 3],
    };
    assert_eq!((on(1), on(3)), (target(3), target(1)));
    assert!(!games.0.contains_key(&2));
}

#[test]
fn a_model_counts_for_shared_vehicles_of_it_too() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let model = Target::Model {
        model: 5,
        offset: [0.0; 3],
    };
    registry.create("garage", spec(model), LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    let targets: Vec<Target> = games.0[&1].values().map(|item| item.target).collect();
    assert_eq!(targets.len(), 2);
    assert!(targets.contains(&model));
    // Far from every vehicle only the games' own objects are left.
    assert_eq!(games.only(2).target, model);
}

#[test]
fn an_area_shows_it_to_who_is_in_it_wherever_they_stand() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let area = Spec {
        on: On::Area { at: [500.0; 3] },
        ..spec(at(0.0))
    };
    let id = registry.create("shop", area, LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    assert!(games.0.is_empty());
    assert!(!registry.used(&world, now, 2, (id, None)));
    assert!(registry.in_area("shop", id, 2, true));
    games.step(&mut registry, &world, now);
    let prompt = games.only(2);
    assert!(!prompt.facing && prompt.radius > 1000.0);
    assert!(registry.used(&world, now, 2, (id, None)));
    registry.in_area("shop", id, 2, false);
    games.step(&mut registry, &world, now);
    assert!(games.labels(2).is_empty());
}

#[test]
fn a_game_without_the_list_shows_the_first_option() {
    let (world, mut registry, now) = (world(), Registry::default(), Instant::now());
    let mut games = Games::default();
    let support = Support {
        menu: false,
        ..Support::ALL
    };
    registry.support(1, support);
    let options = vec![option(1, "One"), option(2, "Two")];
    registry.create("cafe", counter(options), LIMITS).unwrap();
    games.step(&mut registry, &world, now);
    assert_eq!(games.labels(1), ["One"]);
}

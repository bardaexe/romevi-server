// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every player's switcher against a world of its own: what the games are sent, and which of
//! their words count.

use super::super::view::{EntityView, Nearby};
use super::*;

/// The players connected, and whether each is spawned and alive.
struct World(BTreeMap<u64, (bool, bool)>);

impl View for World {
    fn player(&self, id: u64) -> Option<PlayerView> {
        let (spawned, alive) = *self.0.get(&id)?;
        Some(PlayerView {
            position: None,
            heading: 0.0,
            alive,
            spawned,
            bucket: 0,
            in_vehicle: false,
        })
    }
    fn entity(&self, _id: u32) -> Option<EntityView> {
        None
    }
    fn near(&self, _at: [f32; 3], _radius: f32, _bucket: u32) -> Vec<Nearby> {
        Vec::new()
    }
    fn players(&self) -> Vec<u64> {
        self.0.keys().copied().collect()
    }
}

fn world() -> World {
    World(BTreeMap::from([(1, (true, true)), (2, (true, true))]))
}

fn named(name: &str) -> Character {
    Character {
        name: name.to_owned(),
        ..Character::default()
    }
}

/// Player 1 offered `ids` by `shop`, on a game that shows them.
fn offered(ids: &[&str]) -> Switchers {
    let mut all = Switchers::default();
    all.supports(1, true);
    for id in ids {
        all.add(1, ("shop", id), named(id), None).unwrap();
    }
    all
}

fn entries(out: &[(u64, ToClient)]) -> Option<&[wire::Entry]> {
    out.iter().rev().find_map(|(_, packet)| match packet {
        ToClient::UiSwitcher { entries, .. } => Some(entries.as_slice()),
        _ => None,
    })
}

#[test]
fn a_game_that_never_said_it_has_one_is_sent_nothing() {
    let world = world();
    let mut all = Switchers::default();
    all.add(1, ("shop", "maya"), named("Maya"), None).unwrap();
    assert!(all.take_out().is_empty());
    assert_eq!(all.open(&world, 1), Err("unsupported"));
    // It says so late: what it missed comes then.
    all.supports(1, true);
    let out = all.take_out();
    assert_eq!(entries(&out).unwrap()[0].name, "Maya");
    assert!(all.take_out().is_empty(), "nothing changed");
    // One that cannot show it is sent nothing either.
    all.supports(2, false);
    all.add(2, ("shop", "leo"), named("Leo"), None).unwrap();
    assert!(all.take_out().is_empty());
}

#[test]
fn a_choice_counts_once_and_only_of_an_open_entry() {
    let mut all = offered(&["maya", "leo", "zoe"]);
    all.set_current(1, "shop", Some("maya")).unwrap();
    let locked = Character {
        locked: Some("In prison".into()),
        ..named("Zoe")
    };
    all.change(1, ("shop", "zoe"), locked, None).unwrap();
    let out = all.take_out();
    let keys: Vec<u32> = entries(&out).unwrap().iter().map(|e| e.key).collect();
    let chosen = Left::Chosen;
    assert!(
        !all.game_closed(1, chosen, Some(keys[1])),
        "it never opened"
    );
    for refused in [Some(keys[0]), Some(keys[2]), Some(999), None] {
        all.game_opened(1);
        assert!(!all.game_closed(1, chosen, refused), "{refused:?}");
    }
    all.take_fired();
    all.game_opened(1);
    assert!(all.game_closed(1, chosen, Some(keys[1])));
    assert!(!all.game_closed(1, chosen, Some(keys[1])), "once");
    let reason = "chosen";
    let expected = Fired::Chosen {
        resource: "shop".into(),
        player: 1,
        id: "leo".into(),
    };
    let closed = Fired::Closed { player: 1, reason };
    assert_eq!(all.take_fired(), [closed, expected]);
}

#[test]
fn the_last_entry_taken_away_closes_it_and_leaves_nothing_to_open() {
    let world = world();
    let mut all = offered(&["maya", "leo"]);
    all.game_opened(1);
    all.take_out();
    assert!(all.remove(1, "shop", "maya"));
    assert!(!all.remove(1, "shop", "maya"));
    assert_eq!(entries(&all.take_out()).unwrap().len(), 1);
    assert!(all.is_open(1), "one is left");
    all.stopped("shop");
    assert_eq!(entries(&all.take_out()).unwrap().len(), 0);
    assert!(!all.is_open(1));
    let reason = "empty";
    assert_eq!(all.take_fired(), [Fired::Closed { player: 1, reason }]);
    assert_eq!(all.open(&world, 1), Err("empty"));
}

#[test]
fn a_death_closes_it_and_a_held_spawn_does_not_keep_it_shut() {
    let mut world = world();
    let connected = BTreeSet::from([1, 2]);
    let mut all = offered(&["maya"]);
    // Not in the world yet: a character may be chosen first.
    world.0.insert(1, (false, false));
    assert_eq!(all.open(&world, 1), Ok(()));
    all.maintain(&world, &connected);
    let out = all.take_out();
    assert!(matches!(
        out.last(),
        Some((1, ToClient::UiSwitcherShow { open: true }))
    ));
    all.game_opened(1);
    world.0.insert(1, (true, false));
    all.maintain(&world, &connected);
    assert_eq!(
        all.take_out(),
        [(1, ToClient::UiSwitcherShow { open: false })]
    );
    let reason = "dead";
    assert_eq!(all.take_fired(), [Fired::Closed { player: 1, reason }]);
    assert_eq!(all.open(&world, 1), Err("dead"));
}

#[test]
fn resources_keep_to_their_own_entries_and_a_player_has_as_many_as_they_give() {
    let mut all = offered(&["maya"]);
    let maya = ("shop", "maya");
    assert_eq!(all.add(1, maya, named("M"), None), Err("exists"));
    all.add(1, ("jobs", "maya"), named("Other"), None).unwrap();
    all.set_current(1, "shop", Some("maya")).unwrap();
    // Another resource with none of its own current leaves the mark where it is.
    all.set_current(1, "jobs", None).unwrap();
    assert!(all.entries(1, "shop")[0].2);
    assert_eq!(all.entries(1, "jobs").len(), 1);
    assert!(all.clear(1, "jobs"));
    for more in 1..1000 {
        let id = more.to_string();
        let character = Character {
            look: Some(Look::new(7, vec![u32::MAX; 40])),
            ..named(&id)
        };
        all.add(1, ("shop", &id), character, None).unwrap();
    }
    // They go in as many packets as they need, the last of which says that it is the last.
    let sent: Vec<(usize, bool)> = all
        .take_out()
        .iter()
        .filter_map(|(_, packet)| match packet {
            ToClient::UiSwitcher { entries, more } => Some((entries.len(), *more)),
            _ => None,
        })
        .collect();
    assert_eq!(sent.iter().map(|(count, _)| count).sum::<usize>(), 1000);
    let last = sent.iter().position(|(_, more)| !more);
    assert!(sent.len() > 1 && last == Some(sent.len() - 1), "{sent:?}");
}

#[test]
fn what_it_shows_is_a_script_s_word_until_its_resource_stops() {
    let mut all = offered(&["maya"]);
    let shown = |out: &[(u64, ToClient)]| {
        out.iter().find_map(|(_, packet)| match packet {
            ToClient::UiSwitcherOptions(options) => Some(*options),
            _ => None,
        })
    };
    assert_eq!(shown(&all.take_out()), None, "nothing said, nothing shown");
    let options = Options {
        name: true,
        slots: std::num::NonZeroU16::new(3),
        ..Options::default()
    };
    all.game_opened(1);
    all.set_options(1, "shop", options);
    assert_eq!(all.options(1), options);
    assert_eq!(shown(&all.take_out()), Some(options), "also while it is up");
    all.set_options(1, "shop", options);
    assert_eq!(shown(&all.take_out()), None, "nothing changed");
    all.reconnected(1);
    all.supports(1, true);
    assert_eq!(shown(&all.take_out()), Some(options), "a new game hears it");
    all.stopped("jobs");
    assert_eq!(all.options(1), options);
    all.stopped("shop");
    assert_eq!(shown(&all.take_out()), Some(Options::default()));
}

#[test]
fn a_script_puts_the_highlight_on_an_entry_of_its_own() {
    let mut all = offered(&["maya", "leo"]);
    let key = entries(&all.take_out()).unwrap()[1].key;
    assert_eq!(all.select(1, "jobs", "leo"), Err("gone"));
    assert_eq!(all.select(1, "shop", "zoe"), Err("gone"));
    assert_eq!(all.select(1, "shop", "leo"), Ok(()));
    assert_eq!(all.take_out(), [(1, ToClient::UiSwitcherSelect { key })]);
    assert!(all.take_out().is_empty(), "once");
}

#[test]
fn a_reconnected_game_is_sent_everything_again_once_it_says_so() {
    let mut all = offered(&["maya"]);
    all.take_out();
    all.game_opened(1);
    all.reconnected(1);
    assert!(!all.is_open(1));
    assert!(all.take_out().is_empty());
    all.supports(1, true);
    assert_eq!(entries(&all.take_out()).unwrap().len(), 1);
}

#[test]
fn a_picture_that_is_none_is_refused_and_the_entry_with_it() {
    let mut all = offered(&[]);
    let maya = ("shop", "maya");
    let refused = all.add(1, maya, named("Maya"), Some(b"text"));
    assert_eq!(refused, Err("not-png"));
    assert!(all.entries(1, "shop").is_empty());
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_game::world_loot::{Item, Look};
use romevi_session::features::SYSTEMS;

use super::world_loot::{Held, MOST_AT_ONCE, SYSTEM, State, Step, steps};

fn item(handle: u32, visible: bool) -> Item {
    Item {
        address: u64::from(handle) * 0x110,
        handle,
        visible,
    }
}

fn look(items: &[Item], safes: &[Item]) -> Look {
    Look {
        items: items.to_vec(),
        safes: safes.to_vec(),
        ..Look::default()
    }
}

#[test]
fn it_is_a_game_system_that_is_on_by_default() {
    assert!(SYSTEMS.contains(&(SYSTEM, true)));
}

#[test]
fn off_hides_what_the_game_shows_and_empties_each_safe_once() {
    let mut held = Held::default();
    let (shown, hidden, safe) = (item(1, true), item(2, false), item(3, true));
    let seen = look(&[shown, hidden], &[safe]);
    assert_eq!(
        steps(false, &mut held, &seen),
        [Step::Empty(safe), Step::Hide(shown)]
    );
    // Carried out: nothing more to do.
    held.hidden.insert(1);
    held.emptied.insert(3);
    let after = look(&[item(1, false), hidden], &[safe]);
    assert!(steps(false, &mut held, &after).is_empty());
    // The game shows it again: hidden again.
    assert_eq!(
        steps(false, &mut held, &seen),
        [Step::Hide(shown)],
        "also one hidden before"
    );
}

#[test]
fn a_safe_the_game_refused_is_asked_again() {
    let mut held = Held::default();
    let safe = item(3, true);
    for _ in 0..2 {
        assert_eq!(
            steps(false, &mut held, &look(&[], &[safe])),
            [Step::Empty(safe)]
        );
    }
}

#[test]
fn on_gives_back_only_what_was_done_here() {
    let mut held = Held {
        hidden: BTreeSet::from([1]),
        emptied: BTreeSet::from([3]),
    };
    let (ours, the_game_s) = (item(1, false), item(2, false));
    let (safe, other_safe) = (item(3, true), item(4, true));
    assert_eq!(
        steps(
            true,
            &mut held,
            &look(&[ours, the_game_s], &[safe, other_safe])
        ),
        [Step::Refill(safe), Step::Show(ours)]
    );
    let nothing = &mut Held::default();
    assert!(steps(true, nothing, &look(&[ours], &[safe])).is_empty());
}

#[test]
fn what_is_no_longer_loaded_is_forgotten() {
    let mut held = Held {
        hidden: BTreeSet::from([1, 2]),
        emptied: BTreeSet::from([3]),
    };
    steps(true, &mut held, &look(&[item(2, false)], &[]));
    assert_eq!(held.hidden, BTreeSet::from([2]));
    assert!(held.emptied.is_empty());
}

#[test]
fn a_look_does_a_bounded_number_of_steps() {
    let items: Vec<Item> = (0..200).map(|handle| item(handle, true)).collect();
    let steps = steps(false, &mut Held::default(), &look(&items, &[]));
    assert_eq!(steps.len(), MOST_AT_ONCE);
}

#[test]
fn after_a_switch_the_next_server_s_setting_counts() {
    let (kept, new) = (item(1, false), item(2, true));
    let seen = look(&[kept, new], &[]);
    let after_a_switch = || {
        let mut state = State::NEW;
        // The last server had it off, and one item was not given back in time.
        state.held.hidden.insert(1);
        state.looked = Some(Instant::now());
        state.forget_server();
        assert_eq!(state.looked, None, "the next server's first frame looks");
        state
    };
    // The next server has it on: what the last one hid is shown, nothing is hidden.
    assert_eq!(
        steps(true, &mut after_a_switch().held, &seen),
        [Step::Show(kept)]
    );
    // It has it off as well: the item stays hidden, and the new one goes.
    assert_eq!(
        steps(false, &mut after_a_switch().held, &seen),
        [Step::Hide(new)]
    );
}

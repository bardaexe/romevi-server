// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_game::world_loot::stores::Store;
use romevi_game::world_loot::tills::Money;
use romevi_game::world_loot::{Item, Look, Till};
use romevi_session::features::SYSTEMS;

use super::world_loot::{
    GUN_SHOPS, Held, JEWELRY_STORES, MOST_AT_ONCE, On, REGISTERS, SAFES, SHOPS, SYSTEM, State,
    Step, steps,
};

/// A server that turned `world_loot` off and set nothing else: the server says all are off.
const OFF: On = On {
    world: false,
    gun_shops: false,
    jewelry_stores: false,
    shops: false,
    registers: false,
    safes: false,
};

fn item(handle: u32, visible: bool) -> Item {
    Item {
        address: u64::from(handle) * 0x110,
        handle,
        visible,
        store: None,
    }
}

fn till(handle: u32, worth: u32, bundles: u32) -> Till {
    Till {
        item: item(handle, true),
        money: Money { worth, bundles },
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
fn each_is_a_game_system_that_is_on_by_default() {
    for system in [SYSTEM, GUN_SHOPS, JEWELRY_STORES, SHOPS, REGISTERS, SAFES] {
        assert!(SYSTEMS.contains(&(system, true)), "{system}");
    }
}

#[test]
fn what_lies_in_a_store_goes_by_the_store_s_own_switch() {
    let in_store = |handle: u32, store: Option<Store>| Item {
        store,
        ..item(handle, true)
    };
    let all = [
        in_store(1, None),
        in_store(2, Some(Store::Gun)),
        in_store(3, Some(Store::Jewelry)),
        in_store(4, Some(Store::Shop)),
    ];
    let seen = look(&all, &[item(5, true)]);
    let hidden = |on: On| -> Vec<u32> {
        steps(on, &mut Held::default(), &seen)
            .into_iter()
            .filter_map(|step| match step {
                Step::Hide(item) => Some(item.handle),
                _ => None,
            })
            .collect()
    };
    // Jewelers to rob and nothing lying elsewhere.
    let jewelers = On {
        jewelry_stores: true,
        ..OFF
    };
    assert_eq!(hidden(jewelers), [1, 2, 4]);
    // The world as the game has it, but bare gun shops.
    let bare = On {
        gun_shops: false,
        ..On::ALL
    };
    assert_eq!(hidden(bare), [2]);
    let shops = On {
        shops: false,
        ..On::ALL
    };
    assert_eq!(hidden(shops), [4]);
    // The safes have a switch of their own, wherever they stand.
    let safes = On {
        safes: false,
        ..On::ALL
    };
    assert_eq!(
        steps(safes, &mut Held::default(), &seen),
        [Step::Empty(item(5, true))]
    );
}

#[test]
fn a_register_s_money_goes_and_comes_back() {
    let full = Look {
        registers: vec![till(1, 300, 3), till(2, 0, 0)],
        drawers: vec![till(3, 900, 4)],
        ..Look::default()
    };
    let registers_off = On {
        registers: false,
        ..On::ALL
    };
    let mut held = Held::default();
    // The drawers go with the safes, and one with nothing in it is left alone.
    assert_eq!(
        steps(registers_off, &mut held, &full),
        [Step::TakeMoney(till(1, 300, 3))]
    );
    assert_eq!(
        steps(OFF, &mut held, &full),
        [
            Step::TakeMoney(till(1, 300, 3)),
            Step::TakeMoney(till(3, 900, 4))
        ]
    );
    let money = Money {
        worth: 300,
        bundles: 3,
    };
    held.money.insert(1, money);
    let empty = Look {
        registers: vec![till(1, 0, 0)],
        ..Look::default()
    };
    assert!(steps(registers_off, &mut held, &empty).is_empty());
    assert_eq!(
        steps(On::ALL, &mut held, &empty),
        [Step::GiveMoney(item(1, true), money)]
    );
    // Filled again by the game meanwhile: what it holds now stays.
    assert!(steps(On::ALL, &mut held, &full).is_empty());
    assert!(held.money.is_empty());
}

#[test]
fn off_hides_what_the_game_shows_and_empties_each_safe_once() {
    let mut held = Held::default();
    let (shown, hidden, safe) = (item(1, true), item(2, false), item(3, true));
    let seen = look(&[shown, hidden], &[safe]);
    assert_eq!(
        steps(OFF, &mut held, &seen),
        [Step::Empty(safe), Step::Hide(shown)]
    );
    // Carried out: nothing more to do.
    held.hidden.insert(1);
    held.emptied.insert(3);
    let after = look(&[item(1, false), hidden], &[safe]);
    assert!(steps(OFF, &mut held, &after).is_empty());
    // The game shows it again: hidden again.
    assert_eq!(
        steps(OFF, &mut held, &seen),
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
            steps(OFF, &mut held, &look(&[], &[safe])),
            [Step::Empty(safe)]
        );
    }
}

#[test]
fn on_gives_back_only_what_was_done_here() {
    let mut held = Held {
        hidden: BTreeSet::from([1]),
        emptied: BTreeSet::from([3]),
        ..Held::default()
    };
    let (ours, the_game_s) = (item(1, false), item(2, false));
    let (safe, other_safe) = (item(3, true), item(4, true));
    assert_eq!(
        steps(
            On::ALL,
            &mut held,
            &look(&[ours, the_game_s], &[safe, other_safe])
        ),
        [Step::Refill(safe), Step::Show(ours)]
    );
    let nothing = &mut Held::default();
    assert!(steps(On::ALL, nothing, &look(&[ours], &[safe])).is_empty());
}

#[test]
fn what_is_no_longer_loaded_is_forgotten() {
    let mut held = Held {
        hidden: BTreeSet::from([1, 2]),
        emptied: BTreeSet::from([3]),
        ..Held::default()
    };
    steps(On::ALL, &mut held, &look(&[item(2, false)], &[]));
    assert_eq!(held.hidden, BTreeSet::from([2]));
    assert!(held.emptied.is_empty());
}

#[test]
fn a_look_does_a_bounded_number_of_steps() {
    let items: Vec<Item> = (0..200).map(|handle| item(handle, true)).collect();
    let steps = steps(OFF, &mut Held::default(), &look(&items, &[]));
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
        steps(On::ALL, &mut after_a_switch().held, &seen),
        [Step::Show(kept)]
    );
    // It has it off as well: the item stays hidden, and the new one goes.
    assert_eq!(
        steps(OFF, &mut after_a_switch().held, &seen),
        [Step::Hide(new)]
    );
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_game::pools;
use romevi_session::entity::{EntityId, Kind};
use romevi_session::packet::Appearance;
use serde_json::json;

use super::deletions::{Next, deletes, second_try, waits_for_copy};
use super::orders::{Order, forget_bucket};
use romevi_session::order::{APPEARANCES as APPEARANCE, STREET_ANSWER as ANSWER, STREETS};

/// The streets' order in `order`, read as the session thread reads it.
fn read(order: &Option<romevi_session::Order>) -> Option<Order> {
    order.as_ref().and_then(super::orders::read)
}
use super::state::{Proposed, Streets, cell_of};
use super::tick::{Census, Framework, forget_gone, near_making};

fn found(handle: u32, population: u8) -> pools::Found {
    pools::Found {
        address: 0x10_0000 + u64::from(handle & 0xFF) * 0x400,
        handle,
        position: [0.0; 3],
        population,
    }
}

fn census(kind: u8, found: Vec<pools::Found>) -> pools::Census {
    pools::Census {
        kind,
        pool: pools::Pool {
            address: 0x1_0000,
            base: 0x10_0000,
            stride: 0x400,
            capacity: 64,
            used: found.len() as u32,
            words: 0x2_0000,
            live: 0xC000_0000,
        },
        marked: found.len() as u32,
        skipped: 0,
        found,
    }
}

#[test]
fn only_the_game_s_ambient_population_is_dealt_with_and_what_went_is_forgotten() {
    let vehicles = census(pools::VEHICLE, vec![found(1, 4), found(2, 7)]);
    let peds = census(pools::PED, vec![found(3, 2), found(4, 0), found(5, 5)]);
    let census = Census {
        vehicles: &vehicles,
        peds: &peds,
    };
    let ambient: Vec<(Kind, u32)> = census
        .ambient()
        .map(|(kind, found)| (kind, found.handle))
        .collect();
    assert_eq!(
        ambient,
        [(Kind::Vehicle, 1), (Kind::Ped, 3), (Kind::Ped, 5)]
    );
    let now = Instant::now();
    let mut streets = Streets::default();
    let proposed = |handle| Proposed {
        guid: 0x55,
        handle,
        kind: Kind::Ped,
        model: 1,
        since: now,
        parked: false,
        car: None,
    };
    streets.proposed.insert(1, proposed(3));
    streets.proposed.insert(2, proposed(9));
    streets
        .accepted
        .push((EntityId::new(1 << 20).unwrap(), proposed(8)));
    streets.own.insert(5, now);
    streets.own.insert(6, now);
    streets.stuck.insert(7);
    forget_gone(&mut streets, &census);
    assert_eq!(streets.proposed.keys().copied().collect::<Vec<_>>(), [1]);
    assert!(streets.accepted.is_empty());
    assert_eq!(streets.own.keys().copied().collect::<Vec<_>>(), [5]);
    assert!(streets.stuck.is_empty());
}

#[test]
fn a_refusal_deletes_only_what_the_shared_streets_stand_for() {
    // A resource's refusal, the limits, another game's cell, a double.
    for code in [4, 5, 11, 12] {
        assert!(deletes(code), "{code}");
    }
    // Not in the world, too far, a seat, busy, a state, a car that drives itself: it stays this
    // game's own.
    for code in [6, 7, 8, 9, 10, 14] {
        assert!(!deletes(code), "{code}");
    }
    // The limits, another game's cell and a double wait for a copy to stand for it; nothing
    // stands for what a resource refused.
    for code in [5, 11, 12] {
        assert!(waits_for_copy(code), "{code}");
    }
    assert!(!waits_for_copy(4));
}

#[test]
fn another_bucket_forgets_the_old_one_s_streets() {
    let id = EntityId::new(1_048_576).unwrap();
    let mut streets = Streets {
        on: true,
        size: 128.0,
        ..Streets::default()
    };
    streets.own.insert(7, Instant::now());
    streets.seen.insert(7);
    streets.driving.insert(id, 2);
    streets.pace.given(id, 27.0);
    streets.dealt.insert((id, 1));
    forget_bucket(&mut streets);
    assert!(streets.own.is_empty() && streets.driving.is_empty() && streets.dealt.is_empty());
    assert!(streets.seen.is_empty() && streets.pace.is_empty());
    // The cells stay until the server sends the new bucket's.
    assert!(streets.on);
}

#[test]
fn the_server_s_word_is_read() {
    let cells = crate::world::order_from(
        STREETS,
        json!({"on": true, "empty": false, "size": 128.0, "cells": [[0, 0], [-1, 2]], "peds": 12, "vehicles": 8}),
    );
    assert_eq!(
        read(&cells),
        Some(Order::Cells {
            on: true,
            empty: false,
            size: 128.0,
            cells: [(0, 0), (-1, 2)].into_iter().collect(),
            clear: Vec::new(),
        })
    );
    // A routing bucket without population.
    let empty = crate::world::order_from(
        STREETS,
        json!({"on": false, "empty": true, "size": 128.0, "cells": [], "peds": 0, "vehicles": 0}),
    );
    assert!(matches!(
        read(&empty),
        Some(Order::Cells { on: false, empty: true, ref cells, .. }) if cells.is_empty()
    ));
    let answer = crate::world::order_from(
        ANSWER,
        json!({"accepted": [[3, 1_048_576]], "refused": [[4, 11], [5, 12]]}),
    );
    assert_eq!(
        read(&answer),
        Some(Order::Answer {
            accepted: vec![(3, EntityId::new(1 << 20).unwrap())],
            refused: vec![(4, 11), (5, 12)],
        })
    );
    assert_eq!(
        read(&crate::world::order_from(
            STREETS,
            json!({"on": true, "empty": false, "size": 0.0, "cells": [], "peds": 0, "vehicles": 0})
        )),
        None
    );
}

#[test]
fn appearances_are_read_as_they_can_be_used() {
    let base = 1u64 << 20;
    let looks = crate::world::order_from(
        APPEARANCE,
        json!({"looks": [
            [base, 0xABCD, null],
            [base + 1, 0, 0.45],
            // Dirt past 1 is none; an id that is not one is left out.
            [base + 2, 0, 99.0],
            [7, 1, null]
        ]}),
    );
    // An outfit past 32 bits is no appearance: the order is not read.
    let past = crate::world::order_from(APPEARANCE, json!({"looks": [[base, 1u64 << 40, null]]}));
    assert_eq!(read(&past), None);
    let id = |n: u64| EntityId::new(base + n).unwrap();
    assert_eq!(
        read(&looks),
        Some(Order::Appearance(vec![
            (
                id(0),
                Appearance {
                    outfit: 0xABCD,
                    dirt: None,
                    plate: None,
                }
            ),
            (
                id(1),
                Appearance {
                    outfit: 0,
                    dirt: Some(0.45),
                    plate: None,
                }
            ),
            (id(2), Appearance::default()),
        ]))
    );
    // Another bucket's appearances are forgotten with it.
    let mut streets = Streets::default();
    streets.dressing.known.insert(id(0), Appearance::default());
    streets.dressing.dressed.insert(id(0), 5);
    forget_bucket(&mut streets);
    assert!(streets.dressing.known.is_empty() && streets.dressing.dressed.is_empty());
}

#[test]
fn a_second_try_leaves_what_the_framework_owns_alone() {
    // Gone is gone, whatever else holds.
    assert_eq!(second_try(true, true, false, true), Next::Gone);
    assert_eq!(second_try(false, true, true, false), Next::Gone);
    // The framework's own by now: never deleted again, due or not, first try or second.
    for (again, due) in [(false, false), (false, true), (true, false), (true, true)] {
        assert_eq!(second_try(true, false, again, due), Next::Spared);
    }
    assert_eq!(second_try(false, false, false, false), Next::Wait);
    assert_eq!(second_try(false, false, false, true), Next::Again);
    assert_eq!(second_try(false, false, true, true), Next::Stuck);
}

#[test]
fn nothing_near_what_the_framework_makes_is_untouched() {
    let making = [[100.0, 100.0, 10.0]];
    // Within 5 m over the ground, whatever the height.
    assert!(near_making([103.0, 104.0, 11.2], &making));
    assert!(near_making([100.0, 100.0, -40.0], &making));
    assert!(!near_making([106.0, 100.0, 10.0], &making));
    assert!(!near_making([100.0, 100.0, 10.0], &[]));
    let known = BTreeSet::from([0x10_0400]);
    let framework = Framework {
        known: &known,
        making: &making,
    };
    let at = |handle: u32, position: [f32; 3]| pools::Found {
        position,
        ..found(handle, 2)
    };
    assert!(framework.has(&at(1, [0.0; 3])), "known by address");
    assert!(framework.has(&at(9, [101.0, 99.0, 10.0])), "near a making");
    assert!(!framework.has(&at(9, [0.0; 3])));
}

#[test]
fn cells() {
    assert_eq!(cell_of([-1.0, 130.0, 0.0], 128.0), (-1, 1));
    assert_eq!(cell_of([0.0, -0.5, 0.0], 128.0), (0, -1));
}

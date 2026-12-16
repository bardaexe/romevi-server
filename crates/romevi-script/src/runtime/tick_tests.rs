// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The tick's round over the resources against the walk it replaced: the same resources in the
//! same order, and the same cursor for the next round.

use super::tick::round;
use std::collections::BTreeMap;

/// The most resources a case runs with.
const MOST_RESOURCES: usize = 6;
/// Cursors past the end too: a cursor left by a longer list before a stop.
const MOST_CURSOR: usize = 2 * MOST_RESOURCES;

/// The tick before O-L1: copy every name, then visit by index from the cursor, checking the
/// budget before each. `turns_allowed` stands for the budget: how many checks pass.
fn reference(
    resources: &BTreeMap<String, ()>,
    cursor: usize,
    turns_allowed: usize,
) -> (Vec<String>, usize) {
    let names: Vec<String> = resources.keys().cloned().collect();
    let mut ran = Vec::new();
    let mut cursor = cursor;
    if !names.is_empty() {
        let first = cursor % names.len();
        let mut visited = 0;
        for offset in 0..names.len() {
            if visited >= turns_allowed {
                break;
            }
            visited += 1;
            let name = &names[(first + offset) % names.len()];
            let Some(()) = resources.get(name) else {
                continue;
            };
            ran.push(name.clone());
        }
        cursor = (first + visited) % names.len();
    }
    (ran, cursor)
}

/// [`round`] with the same budget.
fn walked(
    resources: &BTreeMap<String, ()>,
    cursor: usize,
    turns_allowed: usize,
) -> (Vec<String>, usize) {
    let mut ran = Vec::new();
    let mut checks = 0;
    let next = round(
        resources,
        cursor,
        || {
            checks += 1;
            checks <= turns_allowed
        },
        |name, ()| ran.push(name.to_owned()),
    );
    (ran, next)
}

/// Resources named out of start order, as a server starts them.
fn running(count: usize) -> BTreeMap<String, ()> {
    ["mike", "alpha", "zulu", "echo", "bravo", "kilo"]
        .iter()
        .take(count)
        .map(|name| ((*name).to_owned(), ()))
        .collect()
}

#[test]
fn a_round_runs_the_resources_and_moves_the_cursor_as_before() {
    for count in 0..=MOST_RESOURCES {
        let resources = running(count);
        for cursor in 0..=MOST_CURSOR {
            for turns_allowed in 0..=count + 1 {
                assert_eq!(
                    walked(&resources, cursor, turns_allowed),
                    reference(&resources, cursor, turns_allowed),
                    "{count} resources, cursor {cursor}, {turns_allowed} turns"
                );
            }
        }
    }
}

#[test]
fn a_round_cut_short_starts_the_next_with_the_first_left_out() {
    let resources = running(MOST_RESOURCES);
    let (first, cursor) = walked(&resources, 0, 2);
    assert_eq!(first, ["alpha", "bravo"]);
    let (second, cursor) = walked(&resources, cursor, MOST_RESOURCES);
    assert_eq!(second, ["echo", "kilo", "mike", "zulu", "alpha", "bravo"]);
    assert_eq!(cursor, 2);
}

/// Resources stop and start between ticks (a script's stop is carried out after the tick): the
/// cursor carried over lands where the old walk put it.
#[test]
fn resources_that_stop_or_start_between_rounds_keep_the_order_and_cursor() {
    let mut resources = running(MOST_RESOURCES);
    let mut cursor = 0;
    let changes: [(&str, bool); 6] = [
        ("echo", false),
        ("delta", true),
        ("alpha", false),
        ("zulu", false),
        ("aaron", true),
        ("yankee", true),
    ];
    for (turns_allowed, (name, starts)) in changes.into_iter().enumerate() {
        let (ran, next) = walked(&resources, cursor, turns_allowed);
        assert_eq!(
            (ran, next),
            reference(&resources, cursor, turns_allowed),
            "after {turns_allowed} changes"
        );
        cursor = next;
        if starts {
            resources.insert(name.to_owned(), ());
        } else {
            resources.remove(name);
        }
    }
}

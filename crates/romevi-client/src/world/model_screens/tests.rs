// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The targets followed without the game: claimed, shown, missed, ambiguous, given back.

use std::collections::BTreeSet;
use std::time::Duration;

use super::follow::*;
use crate::platform::model_screen::Claim;

const MACHINE: u64 = 0x1111_2222_3333_4444;
const ENTITY: u128 = 0xA1;
const SIZE: (u32, u32) = (1024, 1024);

fn claim(dui: u32, index: Option<u32>) -> Claim {
    Claim {
        dui,
        models: vec![MACHINE],
        index,
        ..Claim::default()
    }
}

fn on(dui: u32) -> On {
    On {
        dui,
        entity: ENTITY,
        model: MACHINE,
        position: [1.0, 2.0, 3.0],
    }
}

fn at(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn alive(_: u128) -> bool {
    true
}

#[test]
fn a_claimed_model_s_target_is_confirmed_then_shown_and_goes_when_freed() {
    let claims = [claim(1, None)];
    assert_eq!(claimed(&claims, MACHINE, 3), Some(1));
    assert_eq!(claimed(&claims, 5, 0), None);
    assert_eq!(claimed(&[claim(1, Some(0))], MACHINE, 1), None);
    let mut targets = Targets::default();
    targets.asked(7, SIZE, at(0));
    assert!(targets.waits(7));
    assert_eq!(
        targets.put(7, Some(on(1)), at(0)),
        Some(Note::Confirmed(7, on(1)))
    );
    assert!(!targets.waits(7));
    assert_eq!(targets.shared()[0].swap, Some(1));
    let shown = BTreeSet::from([7]);
    assert_eq!(
        targets.step(at(1), &shown, &alive, &claims),
        [Note::Shown(7, on(1))]
    );
    assert_eq!(targets.live[0].state, State::Shown(on(1)));
    targets.freed(7);
    assert!(targets.live.is_empty());
}

#[test]
fn a_target_not_shown_in_time_is_missed_and_keeps_the_game_s_picture() {
    let claims = [claim(1, None)];
    let mut targets = Targets::default();
    targets.asked(7, SIZE, at(0));
    targets.put(7, Some(on(1)), at(0));
    assert!(
        targets
            .step(at(1), &BTreeSet::new(), &alive, &claims)
            .is_empty()
    );
    let notes = targets.step(at(0) + SHOW_WAIT, &BTreeSet::new(), &alive, &claims);
    assert_eq!(
        notes,
        [Note::Missed {
            id: 7,
            on: on(1),
            ambiguous: false
        }]
    );
    assert_eq!(targets.shared()[0].swap, None);
}

#[test]
fn another_target_of_the_same_size_makes_the_match_ambiguous() {
    let mut targets = Targets::default();
    targets.asked(3, SIZE, at(0));
    targets.asked(7, SIZE, at(0));
    targets.asked(8, (512, 512), at(0));
    assert_eq!(
        targets.put(7, Some(on(1)), at(0)),
        Some(Note::Missed {
            id: 7,
            on: on(1),
            ambiguous: true
        })
    );
    // Another size is no other's.
    assert_eq!(
        targets.put(8, Some(on(2)), at(0)),
        Some(Note::Confirmed(8, on(2)))
    );
}

#[test]
fn a_put_elsewhere_or_none_in_time_leaves_a_target_unclaimed() {
    let claims = [claim(1, None)];
    let mut targets = Targets::default();
    targets.asked(4, SIZE, at(0));
    assert_eq!(targets.put(4, None, at(0)), None);
    assert_eq!(targets.live[0].state, State::Unclaimed);
    // A second put is not news.
    assert_eq!(targets.put(4, Some(on(1)), at(1)), None);
    targets.asked(5, (256, 256), at(0));
    targets.step(at(0) + ASKED_LONGEST, &BTreeSet::new(), &alive, &claims);
    assert_eq!(targets.live[1].state, State::Unclaimed);
    // A put of a target never asked for is not followed.
    assert_eq!(targets.put(99, Some(on(1)), at(1)), None);
}

#[test]
fn a_claim_taken_back_or_an_entity_gone_gives_the_screen_back() {
    let mut targets = Targets::default();
    targets.asked(7, SIZE, at(0));
    targets.put(7, Some(on(1)), at(0));
    targets.step(at(0), &BTreeSet::from([7]), &alive, &[claim(1, None)]);
    targets.step(at(1), &BTreeSet::new(), &alive, &[]);
    assert_eq!(targets.live[0].state, State::Unclaimed);
    targets.asked(9, (512, 256), at(1));
    targets.put(9, Some(on(2)), at(1));
    targets.step(at(1), &BTreeSet::new(), &|_| false, &[claim(2, None)]);
    assert_eq!(targets.live[1].state, State::Unclaimed);
    assert!(targets.shared().iter().all(|target| target.swap.is_none()));
}

#[test]
fn two_claims_follow_their_own_targets_and_the_list_is_bounded() {
    let mut targets = Targets::default();
    targets.asked(1, SIZE, at(0));
    targets.asked(2, (640, 480), at(0));
    targets.put(1, Some(on(1)), at(0));
    let other = On { model: 42, ..on(2) };
    targets.put(2, Some(other), at(0));
    let swaps: Vec<Option<u32>> = targets.shared().iter().map(|target| target.swap).collect();
    assert_eq!(swaps, [Some(1), Some(2)]);
    for id in 10..10 + TARGETS_MOST as i32 {
        targets.asked(id, (64, 64), at(1));
    }
    assert_eq!(targets.live.len(), TARGETS_MOST);
    // The claimed ones are kept, the oldest unclaimed went.
    assert!(targets.live.iter().any(|target| target.id == 1));
    assert!(targets.live.iter().any(|target| target.id == 2));
}

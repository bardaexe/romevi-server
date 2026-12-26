// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who came into view and who left it: each look against the one before.
use std::collections::{BTreeMap, BTreeSet};

use romevi_session::PlayerId;

use crate::world::sight::watch::{Change, Watch};

/// Who each viewer is shown, by plain ids.
fn shown(pairs: &[(u64, &[u64])]) -> BTreeMap<PlayerId, BTreeSet<PlayerId>> {
    pairs
        .iter()
        .map(|(viewer, targets)| {
            (
                PlayerId::new(*viewer),
                targets.iter().copied().map(PlayerId::new).collect(),
            )
        })
        .collect()
}

/// A change by plain ids.
fn change(viewer: u64, target: u64, gained: bool) -> Change {
    Change {
        viewer: PlayerId::new(viewer),
        target: PlayerId::new(target),
        gained,
    }
}

#[test]
fn the_first_look_reports_everyone_in_view_as_gained() {
    let mut watch = Watch::default();
    assert_eq!(
        watch.look(&shown(&[(1, &[2, 3]), (2, &[]), (3, &[1])])),
        [change(1, 2, true), change(1, 3, true), change(3, 1, true)]
    );
}

#[test]
fn the_same_look_twice_changes_nothing() {
    let mut watch = Watch::default();
    let now = shown(&[(1, &[2]), (2, &[1])]);
    watch.look(&now);
    assert!(watch.look(&now).is_empty());
}

#[test]
fn each_direction_is_its_own() {
    let mut watch = Watch::default();
    watch.look(&shown(&[(1, &[]), (2, &[])]));
    assert_eq!(
        watch.look(&shown(&[(1, &[2]), (2, &[])])),
        [change(1, 2, true)]
    );
    assert_eq!(
        watch.look(&shown(&[(1, &[2]), (2, &[1])])),
        [change(2, 1, true)]
    );
    assert_eq!(
        watch.look(&shown(&[(1, &[]), (2, &[1])])),
        [change(1, 2, false)]
    );
}

#[test]
fn a_player_who_left_is_forgotten_without_a_change() {
    let mut watch = Watch::default();
    watch.look(&shown(&[(1, &[2, 3]), (2, &[1]), (3, &[1])]));
    // Player 2 left: neither 1 losing 2 nor 2 losing 1 is told.
    assert!(watch.look(&shown(&[(1, &[3]), (3, &[1])])).is_empty());
    // A target no longer on the server, still in a stale view, is not one.
    assert!(watch.look(&shown(&[(1, &[3, 9]), (3, &[1])])).is_empty());
    // Player 2 came back in view of 1: a gain, as for anyone new.
    assert_eq!(
        watch.look(&shown(&[(1, &[2, 3]), (2, &[]), (3, &[1])])),
        [change(1, 2, true)]
    );
}

#[test]
fn a_viewer_is_never_its_own_target() {
    let mut watch = Watch::default();
    assert_eq!(
        watch.look(&shown(&[(1, &[1, 2]), (2, &[2])])),
        [change(1, 2, true)]
    );
    assert!(watch.look(&shown(&[(1, &[2]), (2, &[])])).is_empty());
}

#[test]
fn losses_come_first_then_gains_each_by_viewer_then_target() {
    let mut watch = Watch::default();
    watch.look(&shown(&[(1, &[3, 4]), (2, &[4]), (3, &[]), (4, &[])]));
    assert_eq!(
        watch.look(&shown(&[(1, &[2]), (2, &[1, 3]), (3, &[]), (4, &[2])])),
        [
            change(1, 3, false),
            change(1, 4, false),
            change(2, 4, false),
            change(1, 2, true),
            change(2, 1, true),
            change(2, 3, true),
            change(4, 2, true),
        ]
    );
}

#[test]
fn a_change_names_its_hook_and_the_two_players() {
    assert_eq!(
        change(1, 2, true).hook(),
        (
            "Player.OnSightGained",
            vec![serde_json::json!(1), serde_json::json!(2)]
        )
    );
    assert_eq!(change(3, 4, false).hook().0, "Player.OnSightLost");
}

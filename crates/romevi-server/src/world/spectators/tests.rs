// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

fn player(id: u64) -> PlayerId {
    PlayerId::new(id)
}

const HERE: [f32; 3] = [10.0, 20.0, 30.0];

fn point() -> (Feed, [f32; 3]) {
    (
        Feed::Point {
            at: HERE,
            look: None,
        },
        HERE,
    )
}

#[test]
fn one_resource_holds_a_spectator_until_it_lets_go() {
    let mut spectators = Spectators::default();
    assert_eq!(spectators.set(player(1), "arena", point()), Ok(true));
    // Moving the feed is no new spectator.
    let follow = (Feed::Player(player(2)), [0.0; 3]);
    assert_eq!(spectators.set(player(1), "arena", follow), Ok(false));
    assert_eq!(
        spectators.get(player(1)).unwrap().feed,
        Feed::Player(player(2))
    );
    assert_eq!(
        spectators.set(player(1), "other", point()),
        Err(Refused::NotYours)
    );
    assert_eq!(spectators.stop(player(1), "other"), Err(Refused::NotYours));
    assert!(spectators.is(player(1)));
    assert_eq!(spectators.stop(player(1), "arena"), Ok(true));
    assert_eq!(spectators.stop(player(1), "arena"), Ok(false));
    assert!(!spectators.is(player(1)));
}

#[test]
fn a_stopped_resource_lets_its_spectators_go_and_a_feed_keeps_its_last_place() {
    let mut spectators = Spectators::default();
    spectators.set(player(3), "arena", point()).unwrap();
    spectators.set(player(1), "arena", point()).unwrap();
    spectators.set(player(2), "other", point()).unwrap();
    spectators.found(player(2), [1.0, 2.0, 3.0]);
    assert_eq!(spectators.get(player(2)).unwrap().at, [1.0, 2.0, 3.0]);
    assert_eq!(spectators.stopped("arena"), [player(1), player(3)]);
    assert!(spectators.is(player(2)));
    spectators.forget(player(2));
    assert!(!spectators.is(player(2)));
}

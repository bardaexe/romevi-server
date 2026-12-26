// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens' rules with made-up reports.

use std::time::Instant;

use super::*;

const MACHINE: u64 = 0x1111_2222_3333_4444;

fn screen(resource: &str) -> Screen {
    Screen {
        resource: resource.into(),
        model: MACHINE,
        position: [10.0, 20.0, 30.0],
    }
}

fn used(resource: &str, on: bool) -> Used {
    Used {
        screen: screen(resource),
        on,
    }
}

const NEAR: Facts = Facts {
    has_pages: true,
    player: Stand {
        at: Some([12.0, 20.0, 30.0]),
        dead: false,
    },
};

/// `NEAR`, with the player at `at`.
fn standing(at: Option<[f32; 3]>) -> Facts {
    let player = Stand { at, ..NEAR.player };
    Facts { player, ..NEAR }
}

/// Everyone stands where [`NEAR`] has them.
fn all_near(_: u64) -> Stand {
    NEAR.player
}

#[test]
fn a_screen_opens_near_the_player_for_a_resource_with_pages_and_closes() {
    let now = Instant::now();
    let mut screens = Screens::default();
    let far = standing(Some([100.0, 20.0, 30.0]));
    assert!(!screens.used(1, used("bank", true), far, now));
    let no_pages = Facts {
        has_pages: false,
        ..NEAR
    };
    assert!(!screens.used(1, used("bank", true), no_pages, now));
    assert!(!screens.used(1, used("bank", true), standing(None), now));
    let dead = Facts {
        player: Stand {
            dead: true,
            ..NEAR.player
        },
        ..NEAR
    };
    assert!(!screens.used(1, used("bank", true), dead, now));
    let mut nowhere = used("bank", true);
    nowhere.screen.position[0] = f32::NAN;
    assert!(!screens.used(1, nowhere, NEAR, now));
    assert!(screens.take_fired().is_empty());
    assert!(screens.used(1, used("bank", true), NEAR, now));
    assert_eq!(screens.open(1), Some(&screen("bank")));
    // Said again it goes on, unheard; another resource's close is not this one's.
    assert!(screens.used(1, used("bank", true), NEAR, now));
    assert!(!screens.used(1, used("shop", false), NEAR, now));
    assert!(screens.used(1, used("bank", false), NEAR, now));
    assert_eq!(screens.open(1), None);
    let fired = screens.take_fired();
    assert_eq!(
        fired,
        [
            Fired::Opened {
                player: 1,
                screen: screen("bank")
            },
            Fired::Closed {
                player: 1,
                screen: screen("bank")
            },
        ]
    );
    let (hook, args) = fired[0].hook();
    assert_eq!(hook, "Player.OnModelScreenOpened");
    assert_eq!(args[1]["model"], "0x1111222233334444");
}

#[test]
fn a_screen_closes_when_its_player_leaves_or_its_resource_stops() {
    let now = Instant::now();
    let mut screens = Screens::default();
    screens.used(1, used("bank", true), NEAR, now);
    screens.used(2, used("shop", true), NEAR, now);
    screens.take_fired();
    screens.stopped("shop");
    assert_eq!(screens.open(2), None);
    assert!(screens.open(1).is_some());
    screens.left(1);
    assert_eq!(screens.open(1), None);
    assert_eq!(screens.take_fired().len(), 2);
}

#[test]
fn a_lost_close_ends_with_the_silence_and_only_a_game_that_goes_on_saying_so_keeps_it() {
    let now = Instant::now();
    let mut screens = Screens::default();
    screens.used(1, used("bank", true), NEAR, now);
    screens.used(2, used("bank", true), NEAR, now);
    let later = now + SCREEN_UNHEARD / 2;
    assert!(screens.used(2, used("bank", true), NEAR, later));
    screens.check(now + SCREEN_UNHEARD, all_near);
    assert_eq!(screens.refuses_transfer(1), (false, false));
    assert!(screens.open(2).is_some());
    screens.check(later + SCREEN_UNHEARD, all_near);
    assert_eq!(screens.open(2), None);
}

#[test]
fn a_player_who_died_or_went_away_has_no_screen_open_whatever_their_game_says() {
    let now = Instant::now();
    let far = [10.0 + SCREEN_LEFT_RANGE + 1.0, 20.0, 30.0];
    let gone = [
        Stand {
            at: Some(far),
            dead: false,
        },
        Stand {
            dead: true,
            ..NEAR.player
        },
    ];
    for stand in gone {
        let mut screens = Screens::default();
        screens.used(1, used("bank", true), NEAR, now);
        screens.check(now, |_| stand);
        assert_eq!(screens.refuses_transfer(1), (false, false));
        // Their game goes on saying that it is open: it is not opened from there.
        let facts = Facts {
            player: stand,
            ..NEAR
        };
        assert!(!screens.used(1, used("bank", true), facts, now));
        assert_eq!(screens.open(1), None);
    }
    // Not known where they are for a moment: it goes on.
    let mut screens = Screens::default();
    screens.used(1, used("bank", true), NEAR, now);
    screens.check(now, |_| Stand::default());
    assert!(screens.open(1).is_some());
}

#[test]
fn another_screen_said_open_ends_the_one_whose_close_was_lost() {
    let now = Instant::now();
    let mut screens = Screens::default();
    screens.used(1, used("bank", true), NEAR, now);
    assert!(screens.used(1, used("shop", true), NEAR, now));
    assert_eq!(screens.open(1), Some(&screen("shop")));
    screens.take_fired();
    let mut next = used("shop", true);
    next.screen.position[0] += SAME_PLACE * 2.0;
    assert!(screens.used(1, next, NEAR, now));
    assert_eq!(screens.take_fired().len(), 2, "one closed, the next opened");
}

#[test]
fn a_transfer_is_refused_while_a_screen_is_open_and_logged_once_a_visit() {
    let now = Instant::now();
    let mut screens = Screens::default();
    assert_eq!(screens.refuses_transfer(1), (false, false));
    screens.used(1, used("bank", true), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (true, true));
    assert_eq!(screens.refuses_transfer(1), (true, false));
    assert_eq!(screens.refuses_transfer(2), (false, false), "nobody else's");
    screens.used(1, used("bank", false), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (false, false));
    screens.used(1, used("bank", true), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (true, true));
}

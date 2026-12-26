// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The screens' rules with made-up reports.

use std::time::{Duration, Instant};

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
    at: Some([12.0, 20.0, 30.0]),
};

#[test]
fn a_screen_opens_near_the_player_for_a_resource_with_pages_and_closes() {
    let now = Instant::now();
    let mut screens = Screens::default();
    let far = Facts {
        at: Some([100.0, 20.0, 30.0]),
        ..NEAR
    };
    assert!(!screens.used(1, used("bank", true), far, now));
    let no_pages = Facts {
        has_pages: false,
        ..NEAR
    };
    assert!(!screens.used(1, used("bank", true), no_pages, now));
    let nowhere = Facts { at: None, ..NEAR };
    assert!(!screens.used(1, used("bank", true), nowhere, now));
    assert!(screens.take_fired().is_empty());
    assert!(screens.used(1, used("bank", true), NEAR, now));
    assert_eq!(screens.open(1), Some(&screen("bank")));
    // One at a time; another resource's close is not this one's.
    assert!(!screens.used(1, used("shop", true), NEAR, now));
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
fn a_screen_closes_when_its_player_leaves_its_resource_stops_or_time_runs_out() {
    let now = Instant::now();
    let mut screens = Screens::default();
    screens.used(1, used("bank", true), NEAR, now);
    screens.used(2, used("shop", true), NEAR, now);
    screens.used(3, used("bank", true), NEAR, now + Duration::from_secs(60));
    screens.take_fired();
    screens.stopped("shop");
    assert_eq!(screens.open(2), None);
    screens.left(1);
    assert_eq!(screens.open(1), None);
    screens.expire(now + SCREEN_USE_LONGEST);
    assert!(screens.open(3).is_some());
    screens.expire(now + Duration::from_secs(60) + SCREEN_USE_LONGEST);
    assert_eq!(screens.open(3), None);
    assert_eq!(screens.take_fired().len(), 3);
}

#[test]
fn a_transfer_is_refused_while_a_screen_is_open_and_logged_once_a_visit() {
    let now = Instant::now();
    let mut screens = Screens::default();
    assert_eq!(screens.refuses_transfer(1), (false, false));
    screens.used(1, used("bank", true), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (true, true));
    assert_eq!(screens.refuses_transfer(1), (true, false));
    screens.used(1, used("bank", false), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (false, false));
    screens.used(1, used("bank", true), NEAR, now);
    assert_eq!(screens.refuses_transfer(1), (true, true));
}

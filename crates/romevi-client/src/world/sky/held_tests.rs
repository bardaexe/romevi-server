// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::sky::{Over, Stage};

use super::flight::View;
use super::held::{Body, EASE_MS, GROUND_LIMIT, Held, Show, Stands};

const HOME: [f32; 3] = [0.0, 0.0, 5.0];
const FAR: [f32; 3] = [900.0, 0.0, 5.0];
const SECOND: Duration = Duration::from_secs(1);

fn over(at: Option<[f32; 3]>) -> Over {
    Over {
        at,
        height: 300.0,
        angle: 90.0,
        heading: 0.0,
        ms: 1000,
    }
}

fn eyes() -> View {
    View {
        at: HOME,
        pitch: 0.0,
        heading: 0.0,
        fov: 60.0,
    }
}

fn standing(at: [f32; 3]) -> Stands {
    Stands {
        at: Some(at),
        travels: false,
        loaded: true,
        own: Some(View { at, ..eyes() }),
    }
}

/// The height of what a frame shows.
fn height(show: Option<Show>) -> f32 {
    match show {
        Some(Show::View(view, _)) => view.at[2],
        other => panic!("a view: {other:?}"),
    }
}

#[test]
fn up_on_and_down_with_the_body_out_of_the_world_meanwhile() {
    let start = Instant::now();
    let mut held = Held::new();
    assert_eq!(held.body(), Body::Free);
    held.go(over(None), eyes(), HOME, start);
    assert_eq!(held.stage(start), Stage::Rising);
    assert_eq!(height(held.step(&standing(HOME), start)), 5.0);
    let up = start + SECOND;
    assert_eq!(height(held.step(&standing(HOME), up)), 305.0);
    assert_eq!((held.stage(up), held.body()), (Stage::Up, Body::Hidden));
    held.go(over(Some(FAR)), eyes(), HOME, up);
    assert_eq!(held.stage(up), Stage::Moving);
    let there = up + SECOND;
    held.step(&standing(HOME), there);
    assert_eq!(held.stage(there), Stage::Up);
    // Down where the player is: back over them first.
    held.land(None, 2000, there);
    held.step(&standing(HOME), there);
    assert_eq!(
        (held.stage(there), held.body()),
        (Stage::Landing, Body::Hidden)
    );
    let above = there + SECOND;
    held.step(&standing(HOME), above);
    assert_eq!(held.body(), Body::Seen);
    let down = above + 2 * SECOND;
    assert_eq!(held.step(&standing(HOME), down), Some(Show::Ease));
    assert_eq!(
        (held.stage(down), held.body()),
        (Stage::Landing, Body::Free)
    );
    let over = down + Duration::from_millis(u64::from(EASE_MS));
    assert_eq!(held.step(&standing(HOME), over), Some(Show::End));
    assert_eq!(held.stage(over), Stage::Down);
}

#[test]
fn it_waits_above_for_the_player_and_the_ground() {
    let start = Instant::now();
    let mut held = Held::new();
    held.go(over(Some(FAR)), eyes(), HOME, start);
    let up = start + SECOND;
    held.land(Some(FAR), 1000, up);
    held.step(&standing(HOME), up);
    assert_eq!(held.body(), Body::Hidden, "they are not there yet");
    for not in [
        Stands {
            travels: true,
            ..standing(FAR)
        },
        Stands {
            loaded: false,
            ..standing(FAR)
        },
    ] {
        held.step(&not, up);
        assert_eq!(held.body(), Body::Hidden);
    }
    let mut late = held;
    held.step(&standing(FAR), up);
    assert_eq!(held.body(), Body::Seen);
    late.step(&standing(HOME), up + GROUND_LIMIT);
    assert_eq!(late.body(), Body::Seen, "never stuck above");
}

#[test]
fn a_way_down_can_be_turned_round() {
    let start = Instant::now();
    let mut held = Held::new();
    held.go(over(None), eyes(), HOME, start);
    let up = start + SECOND;
    held.step(&standing(HOME), up);
    held.land(None, 2000, up);
    held.step(&standing(HOME), up);
    let falling = up + SECOND;
    let low = height(held.step(&standing(HOME), falling));
    assert!(low < 305.0);
    held.go(over(None), eyes(), HOME, falling);
    // From where it was, not from the ground.
    assert_eq!(height(held.step(&standing(HOME), falling)), low);
    assert_eq!(held.body(), Body::Hidden);
}

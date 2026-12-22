// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;

use romevi_game::shape::Shapes;
use romevi_session::shape::Shape;

use super::want::{ask_all, want_of};

fn shape(controls: &[(&str, f32)], size: Option<f32>) -> Shape {
    Shape {
        controls: controls
            .iter()
            .map(|(k, v)| ((*k).to_owned(), *v))
            .collect(),
        size,
    }
}

#[test]
fn a_shape_becomes_the_games_controls_and_a_control_it_lacks_is_left_out() {
    let want = want_of(
        3,
        &shape(&[("biceps", 0.5), ("0x0B8484E2", 1.0)], Some(1.1)),
    );
    assert_eq!(want.controls.len(), 1, "the head's size is never offered");
    assert_eq!(want.size, Some(1.1));
}

#[test]
fn every_player_s_shape_is_asked_and_one_no_longer_told_ends() {
    let mut held = Shapes::new();
    let mut told = BTreeMap::from([
        (3, shape(&[("biceps", 0.5)], None)),
        (4, shape(&[], Some(1.1))),
    ]);
    ask_all(&mut held, &told);
    assert_eq!(held.who(), [3, 4]);
    told.remove(&3);
    ask_all(&mut held, &told);
    assert_eq!(held.who(), [4]);
}

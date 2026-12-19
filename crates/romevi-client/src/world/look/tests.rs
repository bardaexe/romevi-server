// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use serde_json::json;

use super::orders::{Inbox, Reading, Shown, Wanted, keep, read};
use super::own::{Keeping, MIN_BETWEEN_CHANGES, keeping, making_failed, may_change};
use super::preview::{Plan, plan};
use crate::game::making::Body;
use crate::world::order_from;

const BODY: u64 = 0xF696_E2E6_6386_F821;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;

fn wanted(token: u32, model: u64, pieces: &[u32]) -> Wanted {
    Wanted {
        token,
        model,
        pieces: pieces.to_vec(),
    }
}

#[test]
fn look_orders_are_read_and_a_preview_needs_a_place() {
    let look = order_from(
        "look",
        json!({"model": BODY, "pieces": [HEAD, EYES], "token": 7}),
    )
    .unwrap();
    assert_eq!(
        read(&look),
        Some(Reading::Become(wanted(7, BODY, &[HEAD, EYES])))
    );
    let preview = order_from(
        "lookPreview",
        json!({"model": BODY, "pieces": [HEAD], "position": [1.0, 2.0, 3.0], "heading": 1.5, "token": 8}),
    )
    .unwrap();
    assert_eq!(
        read(&preview),
        Some(Reading::Preview(Shown {
            look: wanted(8, BODY, &[HEAD]),
            position: [1.0, 2.0, 3.0],
            heading: 1.5,
        }))
    );
    let mut nowhere = romevi_session::order::LookPreview {
        model: BODY,
        pieces: vec![HEAD],
        position: [f32::NAN, 0.0, 0.0],
        heading: 0.0,
        token: 9,
    };
    assert_eq!(
        read(&romevi_session::Order::LookPreview(nowhere.clone())),
        None
    );
    nowhere.position = [0.0; 3];
    nowhere.heading = f32::INFINITY;
    assert_eq!(read(&romevi_session::Order::LookPreview(nowhere)), None);
    let other = order_from("armour", json!({"amount": 5})).unwrap();
    assert_eq!(read(&other), None);
}

#[test]
fn the_newest_order_wins_and_the_one_it_replaced_is_answered_not_made() {
    let mut inbox = Inbox::default();
    keep(&mut inbox, Reading::Become(wanted(1, BODY, &[HEAD])));
    keep(&mut inbox, Reading::Become(wanted(2, BODY, &[EYES])));
    assert_eq!(inbox.become_look, Some(wanted(2, BODY, &[EYES])));
    assert_eq!(
        inbox.answers,
        vec![ToServer::LookMade {
            token: 1,
            made: false,
            missing: vec![]
        }]
    );
    // A preview does not replace a look to become.
    keep(
        &mut inbox,
        Reading::Preview(Shown {
            look: wanted(3, BODY, &[HEAD]),
            position: [0.0; 3],
            heading: 0.0,
        }),
    );
    assert_eq!(inbox.answers.len(), 1);
    assert!(inbox.become_look.is_some() && inbox.preview.is_some());
}

#[test]
fn the_player_s_ped_changes_at_most_once_in_eight_seconds() {
    let start = Instant::now();
    assert!(may_change(start, None));
    assert!(!may_change(start + Duration::from_secs(7), Some(start)));
    assert!(may_change(start + MIN_BETWEEN_CHANGES, Some(start)));
}

#[test]
fn a_made_look_is_kept() {
    let made = 0x1_0000_0000_0000_0001;
    let story = 0x2_0000_0000_0000_0001;
    assert_eq!(keeping(Some(made), made, true), Keeping::Fine);
    assert_eq!(keeping(Some(story), made, true), Keeping::MoveBack);
    assert_eq!(keeping(None, made, true), Keeping::MoveBack);
    assert_eq!(keeping(Some(made), made, false), Keeping::Remake);
}

#[test]
fn a_making_fails_when_it_rests_or_falls_back_to_another_model() {
    assert!(!making_failed(
        &Body::Loading {
            model: BODY,
            frames: 3
        },
        BODY
    ));
    assert!(making_failed(
        &Body::Loading {
            model: crate::game::making::FALLBACK_MODEL,
            frames: 0
        },
        BODY
    ));
    assert!(making_failed(&Body::Resting(10), BODY));
    assert!(!making_failed(&Body::Live(5), BODY));
}

#[test]
fn a_preview_moves_the_same_look_and_makes_another() {
    let shown = |model, pieces: &[u32]| Shown {
        look: wanted(4, model, pieces),
        position: [1.0, 1.0, 1.0],
        heading: 0.5,
    };
    let current: &[u32] = &[HEAD, EYES];
    assert_eq!(plan(None, &shown(0, &[])), Plan::Remove);
    assert_eq!(plan(Some((BODY, current)), &shown(0, &[])), Plan::Remove);
    assert_eq!(plan(None, &shown(BODY, &[HEAD])), Plan::Make);
    assert_eq!(
        plan(Some((BODY, current)), &shown(BODY, &[HEAD, EYES])),
        Plan::Move
    );
    assert_eq!(
        plan(Some((BODY, current)), &shown(BODY, &[EYES, HEAD])),
        Plan::Make,
        "another order of pieces is another look"
    );
}

#[test]
fn a_look_whose_every_piece_the_game_refused_is_a_bare_body() {
    use super::own::bare;
    assert!(bare(&[1, 2], &[2, 1]));
    assert!(!bare(&[1, 2], &[2]));
    // No pieces asked for: the model's own look, not a bare body.
    assert!(!bare(&[], &[]));
    assert!(!bare(&[1], &[]));
}

#[test]
fn a_new_body_is_given_back_the_health_the_game_took() {
    use super::vitals::{Correction, Vitals, correction, worth_keeping};
    let wanted = Vitals {
        health: 150,
        max: 200,
    };
    // The game kept it: nothing to set.
    assert_eq!(correction(wanted, wanted, 200), Correction::default());
    // The game took health off: it is given back; a maximum read as a part of what was set is
    // given again in proportion.
    let read = Vitals {
        health: 76,
        max: 130,
    };
    assert_eq!(
        correction(wanted, read, 200),
        Correction {
            max: Some(307),
            health: Some(150)
        }
    );
    // Health the game added is kept.
    let more = Vitals {
        health: 180,
        max: 200,
    };
    assert_eq!(correction(wanted, more, 200), Correction::default());
    // A dead body, or one without a maximum, is not carried.
    assert!(!worth_keeping(Vitals {
        health: 0,
        max: 200
    }));
    assert!(!worth_keeping(Vitals { health: 50, max: 0 }));
    assert!(worth_keeping(wanted));
}

#[test]
fn a_deleted_person_is_asked_again_until_it_is_gone_then_let_go() {
    use super::leftovers::{DELETE_TRIES, Going, going};
    assert_eq!(going(false, 1, false), Going::Gone);
    assert_eq!(going(true, 1, false), Going::Wait);
    assert_eq!(going(true, 1, true), Going::Again);
    assert_eq!(going(true, DELETE_TRIES, true), Going::GiveUp);
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;
use serde_json::json;

use super::orders::{Inbox, Reading, Shown, Wanted, keep, read};
use super::own::{Keeping, MIN_BETWEEN_CHANGES, keeping, making_failed, may_change};
use super::preview::{MIN_BETWEEN_MAKINGS, Plan, plan};
use crate::game::making::Body;
use crate::world::order_from;

const BODY: u64 = 0xF696_E2E6_6386_F821;
/// The other body's model.
const OTHER_BODY: u64 = 0xF78B_B15D_0A04_C78B;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;

fn wanted(token: u32, model: u64, pieces: &[u32]) -> Wanted {
    Wanted {
        token,
        model,
        pieces: pieces.to_vec(),
        variants: Vec::new(),
        height: 0,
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
        variants: Vec::new(),
        height: 0,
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
            missing: vec![],
            heightless: false,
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
            frames: 3,
            hold: crate::game::model_hold::ModelHold::new(BODY),
        },
        BODY
    ));
    assert!(making_failed(
        &Body::loading(crate::game::making::FALLBACK_MODEL),
        BODY
    ));
    assert!(making_failed(&Body::Resting(10), BODY));
    assert!(!making_failed(&Body::Live(5), BODY));
}

#[test]
fn a_preview_moves_the_same_look_changes_the_same_model_and_makes_another() {
    let shown = |model, pieces: &[u32]| Shown {
        look: wanted(4, model, pieces),
        position: [1.0, 1.0, 1.0],
        heading: 0.5,
    };
    let now = Instant::now();
    let current = wanted(1, BODY, &[HEAD, EYES]);
    let other = wanted(1, OTHER_BODY, &[HEAD, EYES]);
    let idle = |current, wanted: &Shown| plan(current, false, wanted, None, now);
    assert_eq!(idle(None, &shown(0, &[])), Plan::Remove);
    assert_eq!(idle(Some(&current), &shown(0, &[])), Plan::Remove);
    assert_eq!(idle(None, &shown(BODY, &[HEAD])), Plan::Make);
    assert_eq!(
        idle(Some(&current), &shown(BODY, &[HEAD, EYES])),
        Plan::Move
    );
    assert_eq!(idle(Some(&current), &shown(BODY, &[HEAD])), Plan::Change);
    assert_eq!(
        idle(Some(&current), &shown(BODY, &[EYES, HEAD])),
        Plan::Change,
        "another order of pieces is changed in place"
    );
    assert_eq!(idle(Some(&other), &shown(BODY, &[HEAD])), Plan::Make);
    // A height is given or changed in place; taken away, the person is made anew.
    let mut tall = shown(BODY, &[HEAD, EYES]);
    tall.look.height = 187;
    assert_eq!(idle(Some(&current), &tall), Plan::Change);
    assert_eq!(idle(Some(&tall.look), &tall), Plan::Move);
    assert_eq!(
        idle(Some(&tall.look), &shown(BODY, &[HEAD, EYES])),
        Plan::Make
    );
    let mut recoloured = shown(BODY, &[HEAD, EYES]);
    recoloured.look.variants = vec![(EYES, 0x55)];
    assert_eq!(
        idle(Some(&current), &recoloured),
        Plan::Change,
        "another colour is changed in place"
    );
}

#[test]
fn a_preview_waits_while_another_is_under_way_but_is_removed_at_once() {
    let shown = |model, pieces: &[u32]| Shown {
        look: wanted(5, model, pieces),
        position: [0.0; 3],
        heading: 0.0,
    };
    let now = Instant::now();
    let current = wanted(1, BODY, &[HEAD]);
    let busy = |wanted: &Shown| plan(Some(&current), true, wanted, None, now);
    assert_eq!(busy(&shown(BODY, &[EYES])), Plan::Wait);
    assert_eq!(busy(&shown(OTHER_BODY, &[EYES])), Plan::Wait);
    assert_eq!(busy(&shown(0, &[])), Plan::Remove);
    // A making at most once a second; a change in place any time.
    let soon = now + MIN_BETWEEN_MAKINGS - Duration::from_millis(1);
    let after = |wanted: &Shown, at| plan(Some(&current), false, wanted, Some(now), at);
    assert_eq!(after(&shown(OTHER_BODY, &[EYES]), soon), Plan::Wait);
    assert_eq!(
        after(&shown(OTHER_BODY, &[EYES]), now + MIN_BETWEEN_MAKINGS),
        Plan::Make
    );
    assert_eq!(after(&shown(BODY, &[EYES]), soon), Plan::Change);
}

#[test]
fn a_change_in_place_takes_off_only_the_categories_of_the_pieces_that_go() {
    use super::change::change_of;
    const SHIRTS: u32 = 10;
    const HATS: u32 = 11;
    const HAIR: u32 = 12;
    let comes_off = |category| category != HAIR;
    let (shirt, other_shirt, hat, scarf, hair, new_shirt, lost) = (1, 2, 3, 4, 5, 6, 7);
    let worn = [
        (shirt, SHIRTS),
        (other_shirt, SHIRTS),
        (hat, HATS),
        (hair, HAIR),
    ];
    let current = [shirt, other_shirt, hat, hair, lost];
    // A shirt swapped: its category comes off, the shirt kept there goes back on.
    let change = change_of(
        &worn,
        &current,
        &[other_shirt, new_shirt, hat, hair, lost],
        &[],
        comes_off,
    )
    .unwrap();
    assert_eq!(change.gone, vec![shirt]);
    assert_eq!(change.may_go, vec![shirt, other_shirt]);
    assert_eq!(
        change.put,
        vec![other_shirt, new_shirt, lost],
        "the kept shirt goes back on, the new one on, the one never drawn is tried again"
    );
    // Only added: nothing comes off.
    let change = change_of(
        &worn,
        &current,
        &[shirt, other_shirt, hat, hair, lost, scarf],
        &[],
        comes_off,
    )
    .unwrap();
    assert!(change.gone.is_empty() && change.may_go.is_empty());
    assert_eq!(change.put, vec![lost, scarf]);
    // A piece never drawn going needs nothing taken off.
    let change = change_of(
        &worn,
        &current,
        &[shirt, other_shirt, hat, hair],
        &[],
        comes_off,
    )
    .unwrap();
    assert!(change.gone.is_empty() && change.put.is_empty());
    // Hair cannot come off: the person is made anew.
    assert_eq!(
        change_of(
            &worn,
            &current,
            &[shirt, other_shirt, hat, lost],
            &[],
            comes_off
        ),
        None
    );
    // A shirt in another colour: its category comes off, both shirts go back on, none is gone.
    let change = change_of(&worn, &current, &current, &[shirt], comes_off).unwrap();
    assert!(change.gone.is_empty());
    assert_eq!(change.may_go, vec![shirt, other_shirt]);
    assert_eq!(change.put, vec![shirt, other_shirt, lost]);
    // Hair in another colour cannot be changed in place.
    assert_eq!(
        change_of(&worn, &current, &current, &[hair], comes_off),
        None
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

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::orders::Wanted;
use super::own_change::{After, Plan, after_change, plan};

const BODY: u64 = 0xF696_E2E6_6386_F821;
/// The other body's model.
const OTHER_BODY: u64 = 0xF78B_B15D_0A04_C78B;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;
/// A piece that only goes on top (made up for the tests).
const MASK: u32 = 0x1234_5678;
/// Heights of the look's list (centimetres).
const TALL: u16 = romevi_session::LOOK_HEIGHTS[4];
const TALLER: u16 = romevi_session::LOOK_HEIGHTS[5];

fn look(token: u32, model: u64, pieces: &[u32], height: u16) -> Wanted {
    Wanted {
        token,
        model,
        pieces: pieces.to_vec(),
        variants: Vec::new(),
        height,
    }
}

/// The plan for `wanted` when `made` is on the player, known, and they are its person.
fn on_the_player(made: &Wanted, wanted: &Wanted) -> Plan {
    plan(Some(made), true, true, wanted)
}

#[test]
fn the_same_model_and_height_with_other_pieces_changes_in_place() {
    let made = look(1, BODY, &[HEAD, EYES], 0);
    let mask_on = look(2, BODY, &[HEAD, EYES, MASK], 0);
    assert_eq!(on_the_player(&made, &mask_on), Plan::InPlace);
    assert_eq!(
        on_the_player(&mask_on, &look(3, BODY, &[HEAD, EYES], 0)),
        Plan::InPlace,
        "a piece taken off"
    );
    let tall = look(4, BODY, &[HEAD], TALL);
    assert_eq!(
        on_the_player(&tall, &look(5, BODY, &[HEAD, MASK], TALL)),
        Plan::InPlace
    );
    let mut recoloured = made.clone();
    recoloured.variants = vec![(HEAD, 1)];
    assert_eq!(on_the_player(&made, &recoloured), Plan::InPlace);
}

#[test]
fn another_model_makes_a_new_person() {
    let made = look(1, BODY, &[HEAD], 0);
    assert_eq!(
        on_the_player(&made, &look(2, OTHER_BODY, &[HEAD], 0)),
        Plan::Make
    );
    assert_eq!(
        on_the_player(&made, &look(3, 0, &[], 0)),
        Plan::Make,
        "the look cleared"
    );
}

#[test]
fn a_height_given_changed_or_taken_away_makes_a_new_person() {
    let short = look(1, BODY, &[HEAD], 0);
    let tall = look(2, BODY, &[HEAD, MASK], TALL);
    assert_eq!(on_the_player(&short, &tall), Plan::Make, "given");
    assert_eq!(
        on_the_player(&tall, &look(3, BODY, &[HEAD], TALLER)),
        Plan::Make,
        "changed"
    );
    assert_eq!(
        on_the_player(&tall, &look(4, BODY, &[HEAD], 0)),
        Plan::Make,
        "taken away"
    );
}

#[test]
fn the_same_look_again_makes_a_new_person_as_before() {
    let made = look(1, BODY, &[HEAD, EYES], 0);
    assert_eq!(
        on_the_player(&made, &look(2, BODY, &[HEAD, EYES], 0)),
        Plan::Make
    );
}

#[test]
fn a_look_not_known_after_a_failed_change_makes_a_new_person() {
    let made = look(1, BODY, &[HEAD], 0);
    let wanted = look(2, BODY, &[HEAD, MASK], 0);
    assert_eq!(plan(Some(&made), false, true, &wanted), Plan::Make);
}

#[test]
fn a_player_who_is_not_the_made_person_makes_a_new_person() {
    let made = look(1, BODY, &[HEAD], 0);
    let wanted = look(2, BODY, &[HEAD, MASK], 0);
    assert_eq!(plan(Some(&made), true, false, &wanted), Plan::Make);
}

#[test]
fn nobody_made_yet_makes_a_new_person() {
    assert_eq!(
        plan(None, true, true, &look(1, BODY, &[HEAD], 0)),
        Plan::Make
    );
}

#[test]
fn a_change_that_took_is_made_and_the_next_order_follows() {
    assert_eq!(after_change(true, false), After::Made);
    assert_eq!(after_change(true, true), After::Made);
}

#[test]
fn a_change_that_did_not_take_is_made_anew_with_the_same_order() {
    assert_eq!(after_change(false, false), After::MakeAnew);
}

#[test]
fn a_newer_order_waits_for_the_change_and_goes_next() {
    assert_eq!(after_change(false, true), After::GiveWay);
}

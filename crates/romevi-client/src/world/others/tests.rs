// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::{Action, DRIVER, Gait, PlayerId, Transform};

use super::check::{CHECK_EVERY, CHECK_FIRST, Readings, check_due, check_line};
use super::follow::{opening, waits_for_its_seat};
use super::model::{MODEL_WAIT_FRAMES, ModelStep, first_model, model_step};
use super::stand_in::{REMAKE_FRAMES, StandIn, next_making, restart};
use super::tick::{Presence, presence, worth_telling};
use crate::game::making::{Body, FALLBACK_MODEL, LOAD_FRAMES, Told, first};

fn at(x: f32, gait: Gait, flags: u16) -> Transform {
    Transform::new([x, 0.0, 0.0], std::f32::consts::FRAC_PI_2)
        .unwrap()
        .with_action(Action {
            velocity: [4.0, 0.0, 0.0],
            gait,
            flags,
        })
        .unwrap()
}

#[test]
fn a_stand_in_follows_its_player_s_model_once_it_is_loaded() {
    let (old, new) = (FALLBACK_MODEL, 0x1234_5678);
    // The same model, or a sample that names none: nothing to do.
    assert_eq!(model_step(old, old, true, 0), ModelStep::Keep);
    assert_eq!(model_step(old, 0, true, 0), ModelStep::Keep);
    // Another: wait until it is loaded, then make it again with it.
    assert_eq!(model_step(old, new, false, 0), ModelStep::Wait);
    assert_eq!(
        model_step(old, new, false, LOAD_FRAMES - 1),
        ModelStep::Wait
    );
    assert_eq!(model_step(old, new, true, 10), ModelStep::Swap);
    // Not loaded in time: the old ped stays.
    assert_eq!(model_step(old, new, false, LOAD_FRAMES), ModelStep::GiveUp);
}

#[test]
fn a_new_stand_in_waits_a_moment_for_its_player_s_model() {
    assert_eq!(first_model(0x99, 0), Some(0x99));
    assert_eq!(first_model(0, 0), None);
    assert_eq!(first_model(0, MODEL_WAIT_FRAMES - 1), None);
    assert_eq!(first_model(0, MODEL_WAIT_FRAMES), Some(FALLBACK_MODEL));
    assert_eq!(first_model(0x99, MODEL_WAIT_FRAMES), Some(0x99));
}

#[test]
fn a_new_stand_in_is_put_where_its_player_is_first() {
    let pose = at(4.0, Gait::Run, 0);
    let stand_in = StandIn::new(1);
    assert_eq!(
        opening(stand_in.placed, &pose),
        Some(([4.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2))
    );
    // Once put, it is walked as any other.
    assert_eq!(opening(true, &pose), None);
}

#[test]
fn a_driver_gets_no_car_of_its_own_where_a_shared_one_stands() {
    let at = [10.0, 5.0, 3.0];
    let near = [[80.0, 5.0, 3.0], [10.3, 5.2, 3.9]];
    assert!(waits_for_its_seat(at, near.into_iter()));
    // One parked beside it is another car.
    assert!(!waits_for_its_seat(at, [[12.0, 5.0, 3.0]].into_iter()));
    assert!(!waits_for_its_seat(at, std::iter::empty()));
}

#[test]
fn a_stand_in_gone_from_the_game_rests_and_is_made_again() {
    let id = PlayerId::new(3);
    let mut made = BTreeMap::new();
    let mut stand_in = StandIn::new(next_making(&mut made, id));
    stand_in.model = 0x99;
    stand_in.ped = Body::Live(5);
    assert_eq!(presence(stand_in.seen_valid, true), Presence::There);
    stand_in.seen_valid = true;
    (stand_in.owned, stand_in.placed, stand_in.dead) = (true, true, true);
    stand_in.seated = Some((9, DRIVER));
    stand_in.car = Some((7, Body::Live(9)));
    // Still there: nothing changes.
    assert_eq!(presence(stand_in.seen_valid, true), Presence::There);
    // Gone: it rests, then is made again as the second making, its car to delete.
    assert_eq!(presence(stand_in.seen_valid, false), Presence::Gone);
    let car = restart(
        &mut stand_in,
        Body::Resting(REMAKE_FRAMES),
        next_making(&mut made, id),
    );
    assert_eq!(car.and_then(|car| car.live()), Some(9));
    assert!(matches!(stand_in.ped, Body::Resting(REMAKE_FRAMES)));
    assert_eq!(stand_in.making, 2);
    assert_eq!(stand_in.model, 0x99, "made again with the same model");
    assert!(!stand_in.owned && !stand_in.placed && !stand_in.dead && !stand_in.seen_valid);
    assert!(stand_in.seated.is_none() && stand_in.car.is_none());
    // One never seen live is not made again (its value is what the check line reports).
    assert_eq!(presence(false, false), Presence::NeverThere);
    // A stand-in removed and listed again later is a new making too.
    assert_eq!(StandIn::new(next_making(&mut made, id)).making, 3);
    assert_eq!(next_making(&mut made, PlayerId::new(4)), 1);
    // A loop is told at first, then as it doubles.
    assert!((1..=4).all(worth_telling));
    assert!(!worth_telling(5) && worth_telling(8) && !worth_telling(9));
}

#[test]
fn a_new_making_is_told_again() {
    let id = PlayerId::new(77);
    let (one, two) = (StandIn::new(1), StandIn::new(2));
    assert_eq!(one.name(id), "stand-in of player 77 (making 1)");
    assert!(first(&one.name(id), Told::Live));
    assert!(!first(&one.name(id), Told::Live));
    assert!(
        first(&two.name(id), Told::Live),
        "the second making is said"
    );
}

#[test]
fn a_stand_in_is_checked_10_s_after_it_is_made_then_once_a_minute() {
    let made = Instant::now();
    assert!(!check_due(made, None, made));
    assert!(!check_due(made, None, made + Duration::from_secs(9)));
    assert!(check_due(made, None, made + CHECK_FIRST));
    let checked = made + CHECK_FIRST;
    assert!(!check_due(
        made,
        Some(checked),
        checked + Duration::from_secs(59)
    ));
    assert!(check_due(made, Some(checked), checked + CHECK_EVERY));
}

#[test]
fn the_check_line_says_what_was_read() {
    let readings = Readings {
        wanted: [-3764.1, -421.5, 11.2],
        at: Some([-3764.1, -417.5, 11.2]),
        me: Some([-3764.1, -411.5, 11.2]),
        valid: true,
        census: Some(7),
        mission: true,
        visible: false,
        on_screen: true,
        alpha: Some(255),
        health: Some(200),
        outfit: Some(0xABCD),
        told: "walk",
        age: Some(120.4),
    };
    assert_eq!(
        check_line(PlayerId::new(4), 2, &readings),
        "stand-in of player 4 check: wanted [-3764.1, -421.5, 11.2], is at [-3764.1, -417.5, \
         11.2] (4.0 m), 10.0 m from this player; valid yes; in the ped census yes, population \
         type 7; mission entity yes; visible no; on screen yes; alpha 255; health 200; outfit \
         0000ABCD; last told: walk; newest sample of its player 120 ms old; making 2"
    );
    let unknown = Readings {
        at: None,
        me: None,
        valid: false,
        census: None,
        alpha: None,
        health: None,
        outfit: None,
        age: None,
        told: "nothing",
        ..readings
    };
    assert_eq!(
        check_line(PlayerId::new(4), 1, &unknown),
        "stand-in of player 4 check: wanted [-3764.1, -421.5, 11.2], is at no place the game \
         gives, this player's place unknown; valid no; in the ped census no; mission entity \
         yes; visible no; on screen yes; alpha unknown; health unknown; outfit unknown; last \
         told: nothing; newest sample of its player unknown; making 1"
    );
}

#[test]
fn a_stand_in_holds_the_phone_its_player_holds() {
    use super::phone::{MIN_CHANGE, Step, step, wanted};
    use romevi_session::{Action, Gait, Transform, action, phone};
    let on_foot = |flags: u16| {
        Transform::new([0.0; 3], 0.0)
            .unwrap()
            .with_action(Action {
                velocity: [0.0; 3],
                gait: Gait::Still,
                flags,
            })
            .unwrap()
    };
    let home = action::phone_bits(phone::HOME);
    assert_eq!(wanted(&on_foot(home), false), Some(phone::HOME));
    assert_eq!(wanted(&on_foot(home), true), None, "not while seated");
    assert_eq!(wanted(&on_foot(home | action::DEAD), false), None);
    assert_eq!(wanted(&on_foot(0), false), None);
    let later = Some(MIN_CHANGE);
    assert_eq!(
        step(None, Some(phone::HOME), later, false),
        Step::Create(phone::HOME)
    );
    assert_eq!(
        step(None, Some(phone::HOME), None, false),
        Step::Create(phone::HOME)
    );
    assert_eq!(
        step(Some(phone::HOME), Some(phone::CAMERA), later, false),
        Step::Put(phone::CAMERA)
    );
    assert_eq!(step(Some(phone::HOME), None, later, false), Step::Destroy);
    // Nothing to take out for a closing phone; nothing changes faster than the limit.
    assert_eq!(
        step(None, Some(phone::CLOSING), later, false),
        Step::Nothing
    );
    assert_eq!(
        step(Some(phone::HOME), None, Some(MIN_CHANGE / 2), false),
        Step::Nothing
    );
    assert_eq!(
        step(Some(phone::HOME), Some(phone::HOME), later, false),
        Step::Nothing
    );
    // Its player's phone changed: the one in hand goes, and the new one comes out next.
    assert_eq!(
        step(Some(phone::HOME), Some(phone::HOME), later, true),
        Step::Destroy
    );
    assert_eq!(
        step(None, Some(phone::HOME), later, true),
        Step::Create(phone::HOME)
    );
    assert_eq!(
        step(
            Some(phone::HOME),
            Some(phone::HOME),
            Some(MIN_CHANGE / 2),
            true
        ),
        Step::Nothing
    );
}

#[test]
fn other_players_looks_are_kept_by_player_and_an_empty_entry_removes_one() {
    use super::look::read;
    use romevi_session::Order;
    use romevi_session::order::Looks;
    let (body, head) = (0xF696_E2E6_6386_F821, 0xE90B_86E6);
    let mut table = BTreeMap::new();
    read(
        &mut table,
        &[Order::Looks(Looks {
            looks: vec![(1, body, vec![head]), (2, body, vec![head, 7])],
            variants: vec![(2, vec![(7, 0x55)])],
            heights: vec![(2, 187)],
        })],
    );
    assert_eq!(table.len(), 2);
    assert_eq!(table[&1], romevi_session::Look::new(body, vec![head]));
    assert_eq!(table[&2].variants, vec![(7, 0x55)], "a player's colours");
    assert_eq!(table[&2].height, 187, "a player's height");
    read(
        &mut table,
        &[Order::Looks(Looks {
            looks: vec![(1, 0, vec![]), (2, body, vec![])],
            variants: Vec::new(),
            heights: vec![(2, 162)],
        })],
    );
    assert_eq!(
        table.into_iter().collect::<Vec<_>>(),
        [(2, romevi_session::Look::new(body, vec![]).with_height(162))],
        "a height alone is a look"
    );
    let mut table = BTreeMap::from([(2, romevi_session::Look::new(body, vec![head]))]);
    read(
        &mut table,
        &[Order::Looks(Looks {
            looks: vec![(2, body, vec![])],
            variants: Vec::new(),
            heights: Vec::new(),
        })],
    );
    assert!(
        table.is_empty(),
        "model 0, or no pieces and no height: the model's own look"
    );
}

#[test]
fn a_stand_in_is_dressed_after_its_model_and_made_again_when_its_look_goes() {
    use super::look::{Dressing, dressing};
    use romevi_session::Look;
    let (body, other) = (0xF696_E2E6_6386_F821, 0x1234);
    let (ped, remade) = (5, 6);
    let look = Look::new(body, vec![1, 2]);
    // The stand-in still has another model: it follows the model first.
    assert_eq!(dressing(ped, other, &None, Some(&look)), Dressing::Keep);
    assert_eq!(
        dressing(ped, body, &None, Some(&look)),
        Dressing::Dress(look.clone())
    );
    let worn = Some((ped, look.clone()));
    assert_eq!(dressing(ped, body, &worn, Some(&look)), Dressing::Keep);
    // Made again (another ped), or its look changed: dressed again.
    assert_eq!(
        dressing(remade, body, &worn, Some(&look)),
        Dressing::Dress(look.clone())
    );
    let changed = Look::new(body, vec![3]);
    assert_eq!(
        dressing(ped, body, &worn, Some(&changed)),
        Dressing::Dress(changed.clone())
    );
    // Another colour of a piece is another look.
    let recoloured = Look::with_variants(body, vec![1, 2], vec![(2, 0x55)]);
    assert_eq!(
        dressing(ped, body, &worn, Some(&recoloured)),
        Dressing::Dress(recoloured.clone())
    );
    // Another height alone does not dress it again; a height taken away makes it again.
    let tall = look.clone().with_height(192);
    assert_eq!(
        dressing(ped, body, &worn, Some(&tall)),
        Dressing::Resize(tall.clone())
    );
    let worn_tall = Some((ped, tall));
    assert_eq!(
        dressing(ped, body, &worn_tall, Some(&look)),
        Dressing::Remake
    );
    assert_eq!(
        dressing(
            ped,
            body,
            &worn_tall,
            Some(&changed.clone().with_height(162))
        ),
        Dressing::Dress(changed.clone().with_height(162))
    );
    // Its player went back to the game's own character.
    assert_eq!(dressing(ped, body, &worn, None), Dressing::Remake);
    assert_eq!(dressing(ped, body, &None, None), Dressing::Keep);
}

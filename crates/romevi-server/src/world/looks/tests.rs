// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::MAX_LOOK_PIECES;

/// A street people's body model and two of its pieces.
const BODY: u64 = 0xF696_E2E6_6386_F821;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;

fn look() -> Look {
    Look::new(BODY, vec![HEAD, EYES])
}

/// A clock for the rules: any instant, the times after it added.
fn start() -> Instant {
    Instant::now()
}

fn token_of(order: &Order) -> u32 {
    match order {
        Order::Look(become_order) => become_order.token,
        Order::LookPreview(preview) => preview.token,
        other => panic!("a look order: {other:?}"),
    }
}

#[test]
fn a_look_is_the_player_s_once_their_game_made_it_and_everyone_hears_it() {
    let (mut looks, now) = (Looks::default(), start());
    let (token, order) = looks.become_look(1, look(), now);
    assert_eq!(token_of(&order), token);
    assert!(matches!(&order, Order::Look(b) if b.model == BODY && b.pieces == [HEAD, EYES]));
    assert_eq!(looks.current(1), None, "not before the game made it");
    assert_eq!(
        looks.answered(2, token, true, vec![]),
        None,
        "another player's game"
    );
    let settled = looks
        .answered(1, token, true, vec![EYES])
        .expect("answered");
    assert!(settled.changed);
    assert_eq!(
        settled.outcome,
        Outcome::Answered {
            made: true,
            missing: vec![EYES]
        }
    );
    assert_eq!(looks.current(1), Some(&look()));
    assert_eq!(
        looks.answered(1, token, true, vec![]),
        None,
        "answered once"
    );
    let Order::Looks(drawn) = looks.entry(1) else {
        panic!("looks")
    };
    assert_eq!(drawn.looks, vec![(1, BODY, vec![HEAD, EYES])]);
}

#[test]
fn a_look_the_game_could_not_make_changes_nothing() {
    let (mut looks, now) = (Looks::default(), start());
    let (token, _) = looks.become_look(1, look(), now);
    let settled = looks.answered(1, token, false, vec![]).expect("answered");
    assert!(!settled.changed);
    assert_eq!(looks.current(1), None);
}

#[test]
fn clearing_takes_the_look_once_made_and_everyone_hears_an_empty_entry() {
    let (mut looks, now) = (Looks::default(), start());
    looks.joined(1, Some(look()));
    let (token, order) = looks.clear(1, now);
    assert!(matches!(&order, Order::Look(b) if b.model == 0 && b.pieces.is_empty()));
    assert!(looks.answered(1, token, true, vec![]).unwrap().changed);
    assert_eq!(looks.current(1), None);
    let Order::Looks(drawn) = looks.entry(1) else {
        panic!("looks")
    };
    assert_eq!(drawn.looks, vec![(1, 0, vec![])]);
    assert_eq!(looks.everyone(), None, "nobody has a look");
}

#[test]
fn a_game_whose_push_stream_opens_hears_every_look() {
    let mut looks = Looks::default();
    looks.joined(1, Some(look()));
    looks.joined(2, Some(Look::new(BODY, vec![HEAD])));
    looks.joined(3, None);
    let Some(Order::Looks(drawn)) = looks.everyone() else {
        panic!("looks")
    };
    assert_eq!(
        drawn.looks,
        vec![(1, BODY, vec![HEAD, EYES]), (2, BODY, vec![HEAD])]
    );
}

#[test]
fn a_returning_player_s_spawn_waits_for_their_look_or_the_wait() {
    let (mut looks, now) = (Looks::default(), start());
    assert_eq!(looks.entered(5, now), None, "no look: nothing to make");
    assert!(!looks.spawn_waits(5));
    looks.joined(1, Some(look()));
    let order = looks.entered(1, now).expect("make the kept look");
    assert!(looks.spawn_waits(1));
    assert!(looks.take_released().is_empty());
    // Answered: the spawn may go.
    let settled = looks.answered(1, token_of(&order), true, vec![]).unwrap();
    assert_eq!(settled.asked, Asked::Join);
    assert!(!settled.changed, "the look was theirs already");
    assert!(!looks.spawn_waits(1));
    assert_eq!(looks.take_released(), vec![1]);
    assert!(looks.take_released().is_empty(), "once");
    // Not answered: the wait ends it.
    looks.joined(2, Some(look()));
    looks.entered(2, now).expect("an order");
    assert!(
        looks
            .expired(now + JOIN_WAIT - Duration::from_secs(1))
            .is_empty()
    );
    let late = looks.expired(now + JOIN_WAIT);
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].outcome, Outcome::TimedOut);
    assert_eq!(looks.take_released(), vec![2]);
}

#[test]
fn a_resource_s_order_not_answered_in_time_times_out() {
    let (mut looks, now) = (Looks::default(), start());
    let (token, _) = looks.preview(1, "wardrobe", Some(&look()), [1.0, 2.0, 3.0], 0.5, now);
    assert!(looks.expired(now + ANSWER_WITHIN / 2).is_empty());
    let late = looks.expired(now + ANSWER_WITHIN);
    assert_eq!(late.len(), 1);
    assert_eq!((late[0].token, late[0].player), (token, 1));
    assert_eq!(late[0].asked, Asked::Preview);
    assert_eq!(looks.answered(1, token, true, vec![]), None, "too late");
    assert!(looks.take_released().is_empty(), "a preview holds no spawn");
}

#[test]
fn an_order_not_made_while_a_newer_one_of_its_kind_waits_is_replaced() {
    let (mut looks, now) = (Looks::default(), start());
    let replaced =
        |settled: Option<Settled>| settled.expect("answered").outcome == Outcome::Replaced;
    let (first, _) = looks.preview(1, "wardrobe", Some(&look()), [0.0; 3], 0.0, now);
    let (second, _) = looks.preview(1, "wardrobe", Some(&look()), [0.0; 3], 0.0, now);
    // A look of player 1 and a preview of player 2 replace no preview of player 1.
    let (skin, _) = looks.become_look(1, look(), now);
    let (other, _) = looks.preview(2, "wardrobe", Some(&look()), [0.0; 3], 0.0, now);
    assert!(replaced(looks.answered(1, first, false, vec![])));
    assert!(
        !replaced(looks.answered(1, second, false, vec![])),
        "the newest preview not made is a failure"
    );
    assert!(!replaced(looks.answered(1, skin, false, vec![])));
    assert!(!replaced(looks.answered(2, other, false, vec![])));
    // Made is never replaced, and a newer look replaces an older one too.
    let (made, _) = looks.preview(1, "wardrobe", Some(&look()), [0.0; 3], 0.0, now);
    looks.preview(1, "wardrobe", None, [0.0; 3], 0.0, now);
    assert!(!replaced(looks.answered(1, made, true, vec![])));
    let (old, _) = looks.become_look(1, look(), now);
    looks.clear(1, now + Duration::from_secs(1));
    assert!(replaced(looks.answered(1, old, false, vec![])));
}

#[test]
fn a_preview_of_nothing_removes_the_person_shown() {
    let (mut looks, now) = (Looks::default(), start());
    let (_, order) = looks.preview(1, "wardrobe", None, [0.0; 3], 0.0, now);
    assert!(matches!(&order, Order::LookPreview(p) if p.model == 0 && p.pieces.is_empty()));
}

#[test]
fn a_hold_keeps_the_spawn_until_every_resource_lets_go() {
    let mut looks = Looks::default();
    looks.hold(1, "wardrobe", true);
    looks.hold(1, "intro", true);
    assert!(looks.spawn_waits(1));
    looks.hold(1, "wardrobe", false);
    assert!(looks.spawn_waits(1), "another still holds");
    assert!(looks.take_released().is_empty());
    looks.hold(1, "intro", false);
    assert!(!looks.spawn_waits(1));
    assert_eq!(looks.take_released(), vec![1]);
    // Letting go of a hold that was never there releases nothing.
    looks.hold(2, "wardrobe", false);
    assert!(looks.take_released().is_empty());
}

#[test]
fn a_hold_goes_with_its_resource_and_with_the_player() {
    let mut looks = Looks::default();
    looks.hold(1, "wardrobe", true);
    looks.hold(2, "wardrobe", true);
    looks.hold(2, "intro", true);
    looks.preview(2, "wardrobe", Some(&look()), [0.0; 3], 0.0, start());
    looks.preview(1, "intro", Some(&look()), [0.0; 3], 0.0, start());
    assert_eq!(looks.stopped("wardrobe"), vec![2], "its person is to go");
    assert!(!looks.spawn_waits(1));
    assert!(looks.spawn_waits(2), "intro still holds");
    assert_eq!(looks.take_released(), vec![1]);
    looks.left(2);
    assert!(!looks.spawn_waits(2));
    assert!(looks.take_released().is_empty(), "nobody to spawn");
}

#[test]
fn a_reconnect_ends_what_the_old_game_was_to_answer_and_keeps_the_look() {
    let (mut looks, now) = (Looks::default(), start());
    looks.joined(1, Some(look()));
    looks.entered(1, now).expect("an order");
    let (token, _) = looks.become_look(1, Look::new(BODY, vec![HEAD]), now);
    looks.hold(1, "wardrobe", true);
    let gone = looks.reconnected(1);
    assert_eq!(gone.len(), 2);
    assert!(gone.iter().all(|settled| settled.outcome == Outcome::Gone));
    assert!(gone.iter().any(|settled| settled.token == token));
    assert!(!looks.spawn_waits(1));
    assert!(
        looks.take_released().is_empty(),
        "the spawn went with the game"
    );
    assert_eq!(looks.current(1), Some(&look()));
    assert_eq!(looks.left(1).len(), 0);
    assert_eq!(looks.current(1), None);
}

#[test]
fn a_held_spawn_is_told_once_and_its_release_once() {
    let mut looks = Looks::default();
    assert!(
        looks.take_hold_changes().is_empty(),
        "nothing held, nothing told"
    );
    looks.hold(1, "wardrobe", true);
    assert_eq!(looks.take_hold_changes(), vec![(1, true)]);
    assert!(looks.take_hold_changes().is_empty(), "told once");
    looks.hold(1, "wardrobe", false);
    assert_eq!(looks.take_hold_changes(), vec![(1, false)]);
    assert!(looks.take_hold_changes().is_empty(), "let go told once");
}

#[test]
fn two_resources_holding_tell_once() {
    let mut looks = Looks::default();
    looks.hold(1, "wardrobe", true);
    looks.hold(1, "intro", true);
    assert_eq!(looks.take_hold_changes(), vec![(1, true)]);
    looks.hold(1, "wardrobe", false);
    assert!(looks.take_hold_changes().is_empty(), "intro still holds");
    looks.stopped("intro");
    assert_eq!(looks.take_hold_changes(), vec![(1, false)]);
}

#[test]
fn a_reconnected_game_is_told_again() {
    let mut looks = Looks::default();
    looks.hold(1, "wardrobe", true);
    looks.hold(2, "wardrobe", true);
    assert_eq!(looks.take_hold_changes(), vec![(1, true), (2, true)]);
    looks.reconnected(1);
    looks.left(2);
    assert!(
        looks.take_hold_changes().is_empty(),
        "the new game and the gone player hear nothing"
    );
    looks.hold(1, "wardrobe", true);
    assert_eq!(looks.take_hold_changes(), vec![(1, true)], "told again");
}

#[test]
fn a_game_names_at_most_a_look_s_pieces_as_missing() {
    let (mut looks, now) = (Looks::default(), start());
    let (token, _) = looks.become_look(1, look(), now);
    let many: Vec<u32> = (1..=200).collect();
    let settled = looks.answered(1, token, true, many).unwrap();
    let Outcome::Answered { missing, .. } = settled.outcome else {
        panic!("answered")
    };
    assert_eq!(missing.len(), MAX_LOOK_PIECES);
}

#[test]
fn tokens_are_never_0_and_never_repeat_soon() {
    let (mut looks, now) = (Looks::default(), start());
    looks.last_token = u32::MAX - 1;
    let (first, _) = looks.clear(1, now);
    let (second, _) = looks.clear(1, now);
    assert_eq!(first, u32::MAX);
    assert_eq!(second, 1);
}

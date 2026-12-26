// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

fn want(kind: Kind, id: u64) -> Want {
    Want {
        kind,
        id,
        resource: "gallery".into(),
        reason: String::new(),
    }
}

fn kept(allowed: &[Kind], refused: &[Kind], never_ask: &[Kind]) -> Kept {
    Kept {
        allowed: allowed.iter().copied().collect(),
        refused: refused.iter().copied().collect(),
        never_ask: never_ask.iter().copied().collect(),
    }
}

/// A consent with the launcher's answers heard, and a prompt open for `id` of `kind` at `at`.
fn asking(kind: Kind, id: u64, at: Instant) -> Consent {
    let mut consent = Consent::default();
    consent.heard(Kept::default());
    assert_eq!(consent.want(want(kind, id)), Decision::Waiting);
    assert!(consent.ask("p1".into(), at).is_some());
    consent
}

#[test]
fn a_kind_kept_as_allowed_goes_ahead_at_once() {
    let mut consent = Consent::default();
    consent.heard(kept(&[Kind::Screenshots], &[], &[]));
    assert_eq!(
        consent.want(want(Kind::Screenshots, 1)),
        Decision::Allowed(Grant::Kept)
    );
}

#[test]
fn nothing_is_allowed_when_the_launcher_keeps_no_answers() {
    let mut consent = Consent::default();
    assert_eq!(consent.want(want(Kind::Screen, 1)), Decision::Waiting);
    consent.unkept();
    assert_eq!(
        consent.decided(Kind::Screen),
        [(want(Kind::Screen, 1), Decision::Refused(NOT_ASKABLE))]
    );
    assert_eq!(
        consent.want(want(Kind::Screen, 2)),
        Decision::Refused(NOT_ASKABLE)
    );
    assert!(consent.ask("p".into(), Instant::now()).is_none());
}

#[test]
fn the_player_is_asked_once_then_refused_for_the_session() {
    let start = Instant::now();
    let mut consent = asking(Kind::Microphone, 1, start);
    assert!(consent.answer("p1", Answer::Refuse { never_ask: false }, start + ARM_AFTER));
    assert_eq!(
        consent.decided(Kind::Microphone),
        [(want(Kind::Microphone, 1), Decision::Refused(NOT_ALLOWED))]
    );
    assert_eq!(
        consent.next_answer(),
        Some((Kind::Microphone, false, false))
    );
    // The launcher now keeps it as refused; this session does not ask again.
    consent.heard(kept(&[], &[Kind::Microphone], &[]));
    assert_eq!(
        consent.want(want(Kind::Microphone, 2)),
        Decision::Refused(NOT_ALLOWED)
    );
    // A new session (a fresh state) asks once more.
    let mut next = Consent::default();
    next.heard(kept(&[], &[Kind::Microphone], &[]));
    assert_eq!(next.want(want(Kind::Microphone, 3)), Decision::Waiting);
}

#[test]
fn never_ask_refuses_without_a_prompt() {
    let start = Instant::now();
    let mut consent = asking(Kind::Screen, 1, start);
    assert!(consent.answer("p1", Answer::Refuse { never_ask: true }, start + ARM_AFTER));
    assert_eq!(consent.next_answer(), Some((Kind::Screen, false, true)));
    let mut next = Consent::default();
    next.heard(kept(&[], &[Kind::Screen], &[Kind::Screen]));
    assert_eq!(
        next.want(want(Kind::Screen, 2)),
        Decision::Refused(NOT_ALLOWED)
    );
}

#[test]
fn only_this_time_allows_exactly_one_capture() {
    let start = Instant::now();
    let mut consent = asking(Kind::Screenshots, 1, start);
    assert_eq!(consent.want(want(Kind::Screenshots, 2)), Decision::Waiting);
    assert!(consent.answer("p1", Answer::Once, start + ARM_AFTER));
    assert_eq!(
        consent.decided(Kind::Screenshots),
        [(want(Kind::Screenshots, 1), Decision::Allowed(Grant::Once))]
    );
    assert_eq!(consent.next_answer(), None, "not kept");
    // The second still waits, and is asked about in turn.
    let prompt = consent.ask("p2".into(), start + ARM_AFTER).unwrap();
    assert_eq!(prompt.want.id, 2);
}

#[test]
fn allowing_lets_every_waiting_capture_of_the_kind_go() {
    let start = Instant::now();
    let mut consent = asking(Kind::Screenshots, 1, start);
    assert_eq!(consent.want(want(Kind::Screenshots, 2)), Decision::Waiting);
    assert_eq!(consent.want(want(Kind::Screen, 3)), Decision::Waiting);
    assert!(consent.answer("p1", Answer::Allow, start + ARM_AFTER));
    let decided = consent.decided(Kind::Screenshots);
    assert_eq!(decided.len(), 2);
    assert!(
        decided
            .iter()
            .all(|(_, decision)| *decision == Decision::Allowed(Grant::Kept))
    );
    assert_eq!(
        consent.next_answer(),
        Some((Kind::Screenshots, true, false))
    );
    assert!(
        consent.decided(Kind::Screen).is_empty(),
        "another kind waits"
    );
}

#[test]
fn an_answer_before_the_arm_delay_or_to_another_prompt_is_not_taken() {
    let start = Instant::now();
    let mut consent = asking(Kind::Screen, 1, start);
    assert!(!consent.answer("p1", Answer::Allow, start + ARM_AFTER / 2));
    assert!(!consent.answer("other", Answer::Allow, start + ARM_AFTER));
    assert!(consent.open().is_some());
    assert!(consent.answer("p1", Answer::Allow, start + ARM_AFTER));
}

#[test]
fn a_prompt_not_answered_in_time_is_not_allowed_and_not_kept() {
    let start = Instant::now();
    let mut consent = asking(Kind::Screen, 1, start);
    assert!(!consent.expire(start + ASK_FOR / 2));
    assert!(consent.expire(start + ASK_FOR));
    assert_eq!(
        consent.decided(Kind::Screen),
        [(want(Kind::Screen, 1), Decision::Refused(NOT_ALLOWED))]
    );
    assert_eq!(consent.next_answer(), None);
    assert_eq!(
        consent.want(want(Kind::Screen, 2)),
        Decision::Refused(NOT_ALLOWED)
    );
}

#[test]
fn a_kind_the_launcher_takes_back_is_revoked() {
    let mut consent = Consent::default();
    assert!(
        consent
            .heard(kept(&[Kind::Microphone, Kind::Screen], &[], &[]))
            .is_empty()
    );
    assert!(consent.allows(Kind::Microphone));
    let revoked = consent.heard(kept(&[Kind::Screen], &[], &[]));
    assert_eq!(revoked, [Kind::Microphone].into());
    assert!(!consent.allows(Kind::Microphone));
}

#[test]
fn captures_waiting_are_bounded() {
    let mut consent = Consent::default();
    for id in 0..MOST_WAITING as u64 {
        assert_eq!(consent.want(want(Kind::Screenshots, id)), Decision::Waiting);
    }
    assert_eq!(
        consent.want(want(Kind::Screenshots, 99)),
        Decision::Refused(TOO_MANY)
    );
}

#[test]
fn a_capture_waiting_for_the_launcher_is_decided_once_it_answers() {
    let mut consent = Consent::default();
    assert_eq!(consent.want(want(Kind::Screenshots, 1)), Decision::Waiting);
    assert!(
        consent.ask("p".into(), Instant::now()).is_none(),
        "the launcher first"
    );
    consent.heard(kept(&[Kind::Screenshots], &[], &[]));
    assert_eq!(
        consent.decided(Kind::Screenshots),
        [(want(Kind::Screenshots, 1), Decision::Allowed(Grant::Kept))]
    );
}

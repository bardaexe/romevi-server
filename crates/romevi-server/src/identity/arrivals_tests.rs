// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The arrivals' rules: holds and their order, what is shown and when it is sent, the cap, a
//! stopped resource, an arrival that left.
use super::arrivals::*;
use romevi_session::Held;
use std::time::{Duration, Instant};

fn newcomer(name: &str, profile: Option<u64>) -> Newcomer {
    Newcomer {
        name: name.into(),
        account: profile.map(|profile| format!("acc{profile}")),
        profile,
        lease: None,
    }
}

fn says(message: &str, progress: Option<f32>) -> Held {
    Held {
        message: message.into(),
        progress,
    }
}

const CAP: usize = 8;

#[test]
fn one_hold_then_allow_lets_them_in() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", Some(4)));
    assert!(arrivals.has_profile(4) && !arrivals.has_profile(5));
    let first = arrivals.hold((ana, "bans"), says("Checking", None), CAP, now);
    assert_eq!(first, Ok(Some(says("Checking", None))));
    assert!(arrivals.get(ana).unwrap().decided);
    assert_eq!(arrivals.allow((ana, "bans"), now), Ok(Allowed::Last));
    // The hold stays until the seat is taken.
    assert!(arrivals.get(ana).unwrap().is_held());
    assert!(arrivals.take(ana).is_some());
    assert_eq!(arrivals.allow((ana, "bans"), now), Err(Refusal::Gone));
    assert_eq!(
        arrivals.show((ana, "bans"), says("x", None), now),
        Err(Refusal::Gone)
    );
    assert_eq!(arrivals.get(ana).map(|a| a.who.identifiers()), None);
    assert_eq!(
        newcomer("Ana", Some(4)).identifiers(),
        ["account:acc4", "romevi:4"]
    );
    assert!(newcomer("Bo", None).identifiers().is_empty());
}

#[test]
fn two_holders_both_let_go_and_the_latest_setter_is_shown() {
    let now = Instant::now();
    let later = now + SHOW_GAP;
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", None));
    assert!(
        arrivals
            .hold((ana, "bans"), says("Checking", None), CAP, now)
            .unwrap()
            .is_some()
    );
    // A second holder within the gap: kept for the next flush.
    assert_eq!(
        arrivals.hold((ana, "queue"), says("Position 3", Some(0.5)), CAP, now),
        Ok(None)
    );
    assert!(arrivals.flush(now).is_empty());
    assert_eq!(
        arrivals.flush(later),
        [(ana, says("Position 3", Some(0.5)))]
    );
    assert!(arrivals.flush(later + SHOW_GAP).is_empty(), "sent once");
    // The bans resource sets its message again: it is the latest setter now.
    let again = later + SHOW_GAP;
    assert_eq!(
        arrivals.show((ana, "bans"), says("Still checking", None), again),
        Ok(Some(says("Still checking", None)))
    );
    // It lets go: the queue's message is shown again.
    let after = again + SHOW_GAP;
    assert_eq!(
        arrivals.allow((ana, "bans"), after),
        Ok(Allowed::Others(Some(says("Position 3", Some(0.5)))))
    );
    let holders: Vec<&str> = arrivals.get(ana).unwrap().holders().collect();
    assert_eq!(holders, ["queue"]);
    assert_eq!(arrivals.allow((ana, "queue"), after), Ok(Allowed::Last));
    assert_eq!(
        arrivals.show((ana, "bans"), says("x", None), after),
        Err(Refusal::NotHolding)
    );
}

#[test]
fn unchanged_words_are_not_sent_again() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", None));
    let held = says("Waiting", Some(0.1));
    arrivals.hold((ana, "q"), held.clone(), CAP, now).unwrap();
    assert_eq!(
        arrivals.show((ana, "q"), held, now + Duration::from_secs(1)),
        Ok(None)
    );
}

#[test]
fn the_cap_counts_held_arrivals_and_zero_holds_nobody() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", None));
    let bo = arrivals.arrive(newcomer("Bo", None));
    arrivals.hold((ana, "q"), says("", None), 1, now).unwrap();
    assert_eq!(
        arrivals.hold((bo, "q"), says("", None), 1, now),
        Err(Refusal::Full)
    );
    // One already held may be held by another resource too.
    assert!(arrivals.hold((ana, "bans"), says("", None), 1, now).is_ok());
    let mut none = Arrivals::default();
    let cy = none.arrive(newcomer("Cy", None));
    assert_eq!(
        none.hold((cy, "q"), says("", None), 0, now),
        Err(Refusal::Full)
    );
    assert!(!none.get(cy).unwrap().decided);
    assert_eq!(Refusal::Full.word(), "full");
}

#[test]
fn a_stopped_resource_lets_go() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", None));
    let bo = arrivals.arrive(newcomer("Bo", None));
    arrivals
        .hold((ana, "q"), says("Q", None), CAP, now)
        .unwrap();
    arrivals.hold((bo, "q"), says("Q", None), CAP, now).unwrap();
    arrivals
        .hold((bo, "bans"), says("B", None), CAP, now)
        .unwrap();
    let later = now + SHOW_GAP;
    // The bans' words were never sent (within the gap); the queue's were, so nothing is new.
    let released = arrivals.stopped("bans", later);
    assert_eq!(released, [(bo, Released::Others(None))]);
    assert_eq!(
        arrivals.stopped("q", later),
        [(ana, Released::Free), (bo, Released::Free)]
    );
    assert!(arrivals.stopped("q", later).is_empty());
}

#[test]
fn an_arrival_that_left_is_gone_and_the_oldest_come_first() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", Some(1)));
    let bo = arrivals.arrive(newcomer("Bo", None));
    let ids: Vec<u64> = arrivals.all().map(|(id, _)| id).collect();
    assert_eq!(ids, [ana, bo]);
    assert_eq!(arrivals.len(), 2);
    let left = arrivals.take(ana).unwrap();
    assert_eq!(left.who.name, "Ana");
    assert!(!arrivals.has_profile(1));
    assert_eq!(
        arrivals.hold((ana, "q"), says("", None), CAP, now),
        Err(Refusal::Gone)
    );
    // Numbers are never given again.
    assert!(arrivals.arrive(newcomer("Ana", Some(1))) > bo);
}

#[test]
fn the_log_names_the_held_once_a_minute() {
    let now = Instant::now();
    let mut arrivals = Arrivals::default();
    let ana = arrivals.arrive(newcomer("Ana", None));
    assert_eq!(arrivals.report(now), None, "nobody held");
    arrivals
        .hold((ana, "queue"), says("", None), CAP, now)
        .unwrap();
    arrivals
        .hold((ana, "bans"), says("", None), CAP, now)
        .unwrap();
    assert_eq!(
        arrivals.report(now),
        Some(vec![format!("Ana (arrival {ana}) is held by bans, queue")])
    );
    assert_eq!(arrivals.report(now + Duration::from_secs(59)), None);
    assert!(arrivals.report(now + REPORT_EVERY).is_some());
}

#[test]
fn the_setting_reads_with_its_default() {
    let mut convars = std::collections::BTreeMap::new();
    assert_eq!(cap(&convars), 128);
    convars.insert("sv_connecting_max".into(), "0".into());
    assert_eq!(cap(&convars), 0);
    convars.insert("sv_connecting_max".into(), "9999".into());
    assert_eq!(cap(&convars), 128);
    assert!(SETTINGS[0].check("2048").is_ok() && SETTINGS[0].check("2049").is_err());
}

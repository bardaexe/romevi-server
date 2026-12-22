// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The aim rule against a fake sight: only a change is sent, at most every
//! [`REPORT_EVERY`], and none once they stop aiming.

use std::cell::Cell;
use std::time::Instant;

use romevi_session::packet::ToServer;

use super::aim::{Aim, REPORT_EVERY, Sight};

/// What the fake game says the player aims at, and how often it was asked.
#[derive(Default)]
struct Fake {
    at: Option<u64>,
    asked: Cell<usize>,
}

impl Sight for Fake {
    fn aimed_at(&self) -> Option<u64> {
        self.asked.set(self.asked.get() + 1);
        self.at
    }
}

fn report(target: Option<u64>) -> Option<ToServer> {
    Some(ToServer::Aim { target })
}

#[test]
fn only_a_change_is_sent_and_at_most_every_report_time() {
    let now = Instant::now();
    let (mut aim, mut sight) = (Aim::default(), Fake::default());
    // Aiming at nothing shared is what the server already has.
    assert_eq!(aim.frame(true, &sight, now), None);
    sight.at = Some(3);
    assert_eq!(aim.frame(true, &sight, now), report(Some(3)));
    assert_eq!(aim.frame(true, &sight, now), None);
    // A change too soon waits, then goes.
    sight.at = Some(1_048_577);
    assert_eq!(aim.frame(true, &sight, now), None);
    assert_eq!(
        aim.frame(true, &sight, now + REPORT_EVERY),
        report(Some(1_048_577))
    );
}

#[test]
fn stopping_aiming_clears_it_without_asking_the_game() {
    let now = Instant::now();
    let (mut aim, sight) = (
        Aim::default(),
        Fake {
            at: Some(3),
            ..Fake::default()
        },
    );
    aim.frame(true, &sight, now);
    let asked = sight.asked.get();
    assert_eq!(aim.frame(false, &sight, now + REPORT_EVERY), report(None));
    assert_eq!(sight.asked.get(), asked);
    assert_eq!(aim.frame(false, &sight, now + REPORT_EVERY * 2), None);
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use serde_json::json;
use std::collections::VecDeque;

const QUESTION: Question = Question {
    total: 2000,
    missing: 500,
    files: 3,
    loaded: 100,
};

/// A launcher that answers from a list (the last answer repeats).
struct Fake {
    said: VecDeque<Heard>,
    asked: usize,
}

impl Fake {
    fn new(said: &[Heard]) -> Self {
        Self {
            said: said.iter().cloned().collect(),
            asked: 0,
        }
    }
}

impl Launcher for Fake {
    fn consent(&mut self, _: &Question) -> Heard {
        self.asked += 1;
        if self.said.len() > 1 {
            self.said.pop_front().unwrap()
        } else {
            self.said.front().cloned().unwrap_or(Heard::Unheard)
        }
    }
}

/// Settles `QUESTION` with `fake`; `during` runs at each nap.
fn settled(fake: &mut Fake, mut during: impl FnMut(usize)) -> Option<bool> {
    let stop = AtomicBool::new(false);
    let mut naps = 0;
    settle(fake, true, &QUESTION, &stop, &mut || {
        naps += 1;
        during(naps);
    })
}

#[test]
fn the_launchers_answer_settles_it_at_once() {
    let mut allow = Fake::new(&[Heard::Allow]);
    assert_eq!(settled(&mut allow, |_| panic!("no wait")), Some(true));
    let mut refuse = Fake::new(&[Heard::Refuse]);
    assert_eq!(settled(&mut refuse, |_| panic!("no wait")), Some(false));
}

#[test]
fn an_older_launcher_leaves_the_download_as_it_was() {
    let mut older = Fake::new(&[Heard::Older]);
    assert_eq!(settled(&mut older, |_| panic!("no wait")), Some(true));
    // The game was started to take none, and that launcher has nothing else to say.
    let stop = AtomicBool::new(false);
    let none = settle(&mut older, false, &QUESTION, &stop, &mut || {
        panic!("no wait")
    });
    assert_eq!(none, Some(false));
}

#[test]
fn a_launcher_that_did_not_answer_is_asked_again() {
    let mut fake = Fake::new(&[Heard::Unheard, Heard::Allow]);
    let mut naps = 0;
    assert_eq!(settled(&mut fake, |_| naps += 1), Some(true));
    assert_eq!((fake.asked, naps), (2, NAPS_PER_ASK));
}

#[test]
fn a_stop_ends_the_wait_and_downloads_nothing() {
    let mut fake = Fake::new(&[Heard::Unheard]);
    let stop = AtomicBool::new(false);
    let result = settle(&mut fake, true, &QUESTION, &stop, &mut || {
        stop.store(true, Ordering::Relaxed)
    });
    assert_eq!(result, None);
}

#[test]
fn a_new_server_starts_with_nothing_loaded() {
    loaded(500);
    assert_eq!(loaded_here(), 500);
    begin();
    assert_eq!(loaded_here(), 0);
}

#[test]
fn the_launchers_words_mean_what_they_say() {
    assert_eq!(
        heard(Ok(json!({ "decision": "allow", "name": "x" }))),
        Heard::Allow
    );
    assert_eq!(heard(Ok(json!({ "decision": "refuse" }))), Heard::Refuse);
    assert_eq!(
        heard(Ok(json!({ "decision": "ask", "name": "x", "text": {} }))),
        Heard::Refuse,
        "nobody is asked while playing"
    );
    assert_eq!(heard(Ok(json!({ "decision": "maybe" }))), Heard::Unheard);
    assert_eq!(heard(Ok(json!(null))), Heard::Unheard);
    assert_eq!(
        heard(Err(launcher::Error::Refused(UNKNOWN_REQUEST.into()))),
        Heard::Older
    );
    assert_eq!(
        heard(Err(launcher::Error::Refused("not now".into()))),
        Heard::Unheard,
        "no yes: a refusal for another reason is asked again"
    );
    assert_eq!(heard(Err(launcher::Error::Protocol)), Heard::Unheard);
}

#[test]
fn the_requests_read_as_the_launcher_reads_them() {
    let consent = Request::AssetsConsent {
        total: 2000,
        missing: 500,
        files: 3,
        loaded: 100,
    };
    assert_eq!(
        serde_json::to_value(consent).unwrap(),
        json!({ "op": "assets-consent", "total": 2000, "missing": 500, "files": 3, "loaded": 100 })
    );
}

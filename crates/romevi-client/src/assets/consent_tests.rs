// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use serde_json::json;
use std::collections::VecDeque;

/// Held by each test that asks: the open question is the game run's.
static ALONE: Mutex<()> = Mutex::new(());

const QUESTION: Question = Question {
    total: 2000,
    missing: 500,
    files: 3,
    loaded: 100,
};

/// A launcher that answers from a list (the last answer repeats) and notes what it was told.
struct Fake {
    said: VecDeque<Heard>,
    asked: usize,
    told: Vec<(bool, bool, u64)>,
}

impl Fake {
    fn new(said: &[Heard]) -> Self {
        Self {
            said: said.iter().cloned().collect(),
            asked: 0,
            told: Vec::new(),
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

    fn answer(&mut self, allow: bool, remember: bool, total: u64) {
        self.told.push((allow, remember, total));
    }
}

fn ask() -> Heard {
    Heard::Ask {
        name: "Leaf City".into(),
        text: json!({ "title": "Download this server's files?" }),
    }
}

/// Settles `QUESTION` with `fake`; `during` runs at each nap (where the player may answer).
fn settled(fake: &mut Fake, mut during: impl FnMut(usize)) -> Option<bool> {
    let stop = AtomicBool::new(false);
    let mut naps = 0;
    settle(fake, true, &QUESTION, &stop, &mut || {
        naps += 1;
        during(naps);
    })
}

#[test]
fn the_launchers_standing_answer_settles_it_without_a_page() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut allow = Fake::new(&[Heard::Allow]);
    assert_eq!(settled(&mut allow, |_| panic!("no wait")), Some(true));
    let mut refuse = Fake::new(&[Heard::Refuse]);
    assert_eq!(settled(&mut refuse, |_| panic!("no wait")), Some(false));
    assert!(allow.told.is_empty() && refuse.told.is_empty());
    assert!(open().is_none());
}

#[test]
fn an_older_launcher_leaves_the_download_as_it_was() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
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
fn the_players_answer_on_the_page_goes_to_the_launcher() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    for (choice, allow, remember) in [
        (Choice::Once, true, false),
        (Choice::Remember, true, true),
        (Choice::NotNow, false, false),
    ] {
        let mut fake = Fake::new(&[ask()]);
        let result = settled(&mut fake, |_| {
            let prompt = open().expect("the page asks");
            assert_eq!(prompt.name, "Leaf City");
            assert_eq!(prompt.question, QUESTION);
            assert!(!answered("not this prompt", choice));
            assert!(answered(&prompt.id, choice));
        });
        assert_eq!(result, Some(allow));
        assert_eq!(fake.told, [(allow, remember, QUESTION.total)]);
        assert!(open().is_none(), "the page's question closes");
    }
}

#[test]
fn an_answer_in_the_window_reaches_the_game_at_its_next_ask() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut fake = Fake::new(&[ask(), Heard::Allow]);
    let mut id = None;
    let result = settled(&mut fake, |_| {
        // The same question keeps its prompt while the launcher says "ask".
        let now = open().map(|prompt| prompt.id);
        assert!(id.is_none() || id == now);
        id = now;
    });
    assert_eq!(result, Some(true));
    assert_eq!(fake.asked, 2);
    assert!(fake.told.is_empty(), "nothing to tell: the launcher had it");
    assert!(open().is_none());
}

#[test]
fn a_stop_ends_the_wait_and_downloads_nothing() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut fake = Fake::new(&[ask()]);
    let stop = AtomicBool::new(false);
    let result = settle(&mut fake, true, &QUESTION, &stop, &mut || {
        stop.store(true, Ordering::Relaxed)
    });
    assert_eq!(result, None);
    assert!(open().is_none());
}

#[test]
fn a_new_server_starts_with_nothing_asked_and_nothing_loaded() {
    let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    ask_player(&QUESTION, "Leaf City", Value::Null);
    loaded(500);
    assert!(open().is_some());
    assert_eq!(loaded_here(), 500);
    begin();
    assert!(open().is_none());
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
        Heard::Ask {
            name: "x".into(),
            text: json!({})
        }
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
    let answer = Request::AssetsAnswer {
        allow: true,
        remember: false,
        total: 2000,
    };
    assert_eq!(
        serde_json::to_value(answer).unwrap(),
        json!({ "op": "assets-answer", "allow": true, "remember": false, "total": 2000 })
    );
}

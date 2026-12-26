// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player allows this server, as their launcher says it.
//!
//! The launcher asks the player once, before the join, about what the server said it wants
//! (`romevi_session::permission`), and keeps the answers on their PC. The game asks the launcher
//! every [`ASK_EVERY`] what is allowed now (`permissions`) and refuses everything else without a
//! question: nothing a server sends allows anything here. An answer taken back in the launcher
//! counts at the next ask. A game whose launcher does not know the question does not join
//! ([`are_told`]).

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::permission::{Refusal, SCREENSHOTS, SITE};
use serde::Deserialize;
use serde_json::Value;

use crate::pages::capture::listed;
use crate::platform::launcher::{self, Link, Request};

/// How often the launcher is asked: a yes taken back there counts within this.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// The steps each wait of [`ASK_EVERY`] is cut into, to see a stop sooner.
const WAIT_STEPS: u32 = 10;

/// A kind, with the site for a site.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Wish {
    kind: String,
    #[serde(default)]
    what: Option<String>,
}

/// What the launcher last said.
#[derive(Debug, Default)]
struct State {
    /// What the player allows now.
    allowed: BTreeSet<Wish>,
    /// What they answered at all, a no too.
    answered: BTreeSet<Wish>,
    /// The launcher said it since the game came to the server.
    heard: bool,
    /// A screenshot was taken that the launcher was not told of yet.
    took_screenshot: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    allowed: BTreeSet::new(),
    answered: BTreeSet::new(),
    heard: false,
    took_screenshot: false,
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a server may do something now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Allowed,
    Refused(Refusal),
    /// The launcher has not said yet: the game just came to the server.
    Unknown,
}

/// Whether the player allows this server `kind`.
pub(crate) fn standing(kind: &str) -> Standing {
    let state = state();
    let wish = Wish {
        kind: kind.to_owned(),
        what: None,
    };
    if state.allowed.contains(&wish) {
        return Standing::Allowed;
    }
    if !state.heard {
        Standing::Unknown
    } else if state.answered.contains(&wish) {
        Standing::Refused(Refusal::NotAllowed)
    } else {
        Standing::Refused(Refusal::NotAsked)
    }
}

/// A screenshot was taken for this server: the launcher is told, and says when the last one was.
pub(crate) fn took_screenshot() {
    state().took_screenshot = true;
}

/// Of `sites`, those the player allowed for this server.
pub(crate) fn sites(sites: &[String]) -> Vec<String> {
    let state = state();
    let site_allowed = |site: &String| {
        state.allowed.contains(&Wish {
            kind: SITE.to_owned(),
            what: Some(site.clone()),
        })
    };
    sites
        .iter()
        .filter(|site| site_allowed(site))
        .cloned()
        .collect()
}

/// The game left the server: nothing the player allowed it counts for the next one.
pub(crate) fn clear() {
    *state() = State::default();
}

/// Whether anything a server was allowed is held.
pub(crate) fn holds() -> bool {
    let state = state();
    state.heard || state.took_screenshot
}

/// What the launcher said to `permissions`.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    allowed: BTreeSet<Wish>,
    #[serde(default)]
    answered: BTreeSet<Wish>,
}

/// Take the launcher's answer; one it did not give this time changes nothing. The sites a server's
/// pages reach follow at once, and photos not sent yet are dropped when they are allowed no more.
fn hear(heard: Result<Value, launcher::Error>) {
    let Ok(value) = heard else { return };
    let now: Heard = serde_json::from_value(value).unwrap_or_default();
    let sites = |all: &BTreeSet<Wish>| -> Vec<Wish> {
        all.iter()
            .filter(|wish| wish.kind == SITE)
            .cloned()
            .collect()
    };
    let sites_changed = {
        let mut state = state();
        let changed = sites(&state.allowed) != sites(&now.allowed);
        state.allowed = now.allowed;
        state.answered = now.answered;
        state.heard = true;
        changed
    };
    if sites_changed {
        crate::pages::host::reshow_with_sites();
    }
    if let Standing::Refused(why) = standing(SCREENSHOTS) {
        crate::pages::photo::taken_back(why);
    }
}

/// Tell the launcher which recordings run, when it is due; it says which it lists, and which the
/// player ended there.
fn send_running(link: &Link, counter: &AtomicU64) {
    let Some(running) = listed::due(Instant::now()) else {
        return;
    };
    let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
    let answer = link.request(n, &Request::CaptureRunning { running });
    listed::heard(answer, Instant::now());
}

/// Tell the launcher that a screenshot was taken since it was last told.
fn send_taken(link: &Link, counter: &AtomicU64) {
    if !std::mem::take(&mut state().took_screenshot) {
        return;
    }
    let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
    if let Err(error) = link.request(n, &Request::CaptureTaken) {
        tracing::warn!("permissions: the launcher was not told of a screenshot ({error})");
    }
}

/// Whether this game's launcher knows the question, asked before a join: false only when it refuses
/// it. What it says is of no server yet, and is not taken.
pub(crate) fn are_told(link: &Link, counter: &AtomicU64) -> bool {
    let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
    let answer = link.request(n, &Request::Permissions);
    !matches!(answer, Err(launcher::Error::Refused(_)))
}

/// Asks the launcher what is allowed while the game is on the server; [`Stop`] ends it.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-permissions".into())
        .spawn(move || run(&link, &counter, &flag))
        .ok();
    Stop { stop, worker }
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        hear(link.request(n, &Request::Permissions));
        send_taken(link, counter);
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            send_running(link, counter);
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    send_taken(link, counter);
    send_running(link, counter);
    clear();
}

/// Ends the asking when finished or dropped.
pub(crate) struct Stop {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Stop {
    pub(crate) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// Held by each test that uses what is allowed: it is the game run's.
    pub(crate) static ALONE: Mutex<()> = Mutex::new(());

    /// As if the launcher said that the player allows `allowed`, and answered `answered`.
    pub(crate) fn heard(allowed: &[&str], answered: &[&str]) {
        let list = |kinds: &[&str]| -> Vec<Value> {
            kinds.iter().map(|kind| json!({ "kind": kind })).collect()
        };
        hear(Ok(
            json!({ "allowed": list(allowed), "answered": list(answered) }),
        ));
    }

    #[test]
    fn a_page_reaches_what_the_launcher_allows_and_nothing_on_the_next_server() {
        const MAP: &str = "https://map.example.com";
        const RADIO: &str = "https://radio.example.com";
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let listed = [MAP.to_owned(), RADIO.to_owned()];
        let map_only = || Ok(json!({ "allowed": [{ "kind": "site", "what": MAP }] }));
        clear();
        assert!(
            sites(&listed).is_empty(),
            "nothing before the launcher said"
        );
        hear(map_only());
        assert_eq!(sites(&listed), [MAP]);
        assert!(holds());
        hear(Err(launcher::Error::Protocol));
        assert_eq!(sites(&listed), [MAP], "not answered this once");
        hear(Ok(
            json!({ "allowed": [{ "kind": "site" }], "answered": [] }),
        ));
        assert!(sites(&listed).is_empty(), "taken back");
        // The switch to another server.
        hear(map_only());
        clear();
        assert!(!holds() && sites(&listed).is_empty());
    }

    #[test]
    fn a_refusal_says_whether_the_player_was_asked() {
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        clear();
        assert_eq!(standing(SCREENSHOTS), Standing::Unknown);
        heard(&[SCREENSHOTS], &[SCREENSHOTS]);
        assert_eq!(standing(SCREENSHOTS), Standing::Allowed);
        heard(&[], &[SCREENSHOTS]);
        assert_eq!(
            standing(SCREENSHOTS),
            Standing::Refused(Refusal::NotAllowed)
        );
        heard(&[], &[]);
        assert_eq!(standing(SCREENSHOTS), Standing::Refused(Refusal::NotAsked));
        clear();
    }
}

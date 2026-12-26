// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player allows this server, as their launcher says it.
//!
//! The launcher asks the player once, before the join, about what the server said it wants
//! (`romevi_session::permission`), and keeps the answers on their PC. The game asks the launcher
//! every [`ASK_EVERY`] what is allowed now (`permissions`) and refuses everything else without a
//! question: nothing a server sends allows anything here. An answer taken back in the launcher
//! counts at the next ask. A launcher silent for [`LOST_AFTER`] is gone, and then nothing it said
//! counts any more until it answers again ([`look`]). A game whose launcher does not know the
//! question does not join ([`are_told`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_session::permission::{Refusal, SCREENSHOTS, SITE};
use serde::Deserialize;
use serde_json::Value;

use crate::pages::capture::listed::{self, LOST_AFTER};
use crate::platform::launcher::{self, Link, Request};

/// How often the launcher is asked: a yes taken back there counts within this.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// How often the launcher is told later of what it did not answer to: every [`ASK_EVERY`] for the
/// first while, then this often.
const TELL_LATER_EVERY: Duration = Duration::from_secs(30);
const TELL_LATER_WHILE: Duration = Duration::from_secs(60);
/// The most servers whose last screenshot waits for the launcher.
const MOST_WAITING: usize = 16;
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
    /// What they answered at all since the game came to the server: a no too, and what they took back.
    answered: BTreeSet<Wish>,
    /// When the launcher last said it, since the game came to the server.
    heard: Option<Instant>,
    /// What the launcher knows this server by.
    key: String,
}

impl State {
    /// Whether what the launcher said still counts at `now`.
    fn counts(&self, now: Instant) -> bool {
        self.heard
            .is_some_and(|at| now.saturating_duration_since(at) < LOST_AFTER)
    }

    /// The sites allowed.
    fn sites(&self) -> Vec<Wish> {
        self.allowed
            .iter()
            .filter(|wish| wish.kind == SITE)
            .cloned()
            .collect()
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    allowed: BTreeSet::new(),
    answered: BTreeSet::new(),
    heard: None,
    key: String::new(),
});

/// When each server last took a screenshot, by the launcher's key for it, until the launcher answered: kept
/// when the game leaves that server, as it says whose it was.
static TAKEN: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
/// A thread tells the launcher of what was left when the game left a server.
static TELLS_LATER: AtomicBool = AtomicBool::new(false);

fn taken() -> std::sync::MutexGuard<'static, BTreeMap<String, Instant>> {
    TAKEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a server may do something now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Allowed,
    Refused(Refusal),
    /// The launcher has not said yet (the game just came to the server), or answers no more.
    Unknown,
}

/// Whether the player allows this server `kind`.
pub(crate) fn standing(kind: &str) -> Standing {
    standing_at(kind, Instant::now())
}

fn standing_at(kind: &str, now: Instant) -> Standing {
    let state = state();
    if !state.counts(now) {
        return Standing::Unknown;
    }
    let wish = Wish {
        kind: kind.to_owned(),
        what: None,
    };
    if state.allowed.contains(&wish) {
        return Standing::Allowed;
    }
    if state.answered.contains(&wish) {
        Standing::Refused(Refusal::NotAllowed)
    } else {
        Standing::Refused(Refusal::NotAsked)
    }
}

/// A screenshot was taken for this server: the launcher is told, and says when the last one was.
pub(crate) fn took_screenshot() {
    took_at(Instant::now());
}

fn took_at(now: Instant) {
    let key = state().key.clone();
    let mut taken = taken();
    if taken.len() < MOST_WAITING || taken.contains_key(&key) {
        taken.insert(key, now);
    }
}

/// Of `sites`, those the player allowed for this server.
pub(crate) fn sites(sites: &[String]) -> Vec<String> {
    let state = state();
    let counts = state.counts(Instant::now());
    let site_allowed = |site: &String| {
        counts
            && state.allowed.contains(&Wish {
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
    state().heard.is_some()
}

/// What the launcher said to `permissions`.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    key: String,
    #[serde(default)]
    allowed: BTreeSet<Wish>,
    #[serde(default)]
    answered: BTreeSet<Wish>,
}

/// Take the launcher's answer; one it did not give this time changes nothing. The sites a server's
/// pages reach follow at once, and photos not sent yet are dropped when they are allowed no more.
fn hear(heard: Result<Value, launcher::Error>, at: Instant) {
    let Ok(value) = heard else { return };
    let now: Heard = serde_json::from_value(value).unwrap_or_default();
    let sites_changed = {
        let mut state = state();
        let before = state.sites();
        state.allowed = now.allowed;
        state.answered.extend(now.answered);
        state.heard = Some(at);
        state.key = now.key;
        before != state.sites()
    };
    if sites_changed {
        crate::pages::host::reshow_with_sites();
    }
    if let Standing::Refused(why) = standing(SCREENSHOTS) {
        crate::pages::photo::taken_back(why);
    }
}

/// One frame at `now`: when the launcher has answered no more for [`LOST_AFTER`], what it said is
/// forgotten. The pages reach no site then, and photos not sent yet are dropped.
pub(crate) fn look(now: Instant) {
    let had_sites = {
        let mut state = state();
        if state.heard.is_none() || state.counts(now) {
            return;
        }
        let had = !state.sites().is_empty();
        state.allowed.clear();
        state.heard = None;
        had
    };
    tracing::warn!("permissions: the launcher answers no more: nothing is allowed until it does");
    if had_sites {
        crate::pages::host::reshow_with_sites();
    }
    crate::pages::photo::taken_back(Refusal::NoLauncher);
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

/// Tell the launcher of the screenshots it has not answered to yet: whether none is left. `failed` is
/// whether it did not answer the last time; only the first time is logged.
fn send_taken(link: &Link, counter: &AtomicU64, failed: &mut bool) -> bool {
    let told = tell_taken(Instant::now(), |server, ago| {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        link.request(n, &Request::CaptureTaken { server, ago })
    });
    match told {
        Ok(none_left) => {
            *failed = false;
            none_left
        }
        Err(error) => {
            if !std::mem::replace(failed, true) {
                tracing::warn!(
                    "permissions: the launcher was not told of a screenshot yet ({error})"
                );
            }
            false
        }
    }
}

fn tell_taken(
    now: Instant,
    mut tell: impl FnMut(String, u64) -> Result<Value, launcher::Error>,
) -> Result<bool, launcher::Error> {
    let waiting = taken().clone();
    for (server, at) in waiting {
        let ago = now.saturating_duration_since(at).as_secs();
        tell(server.clone(), ago)?;
        // One taken meanwhile is told next.
        let mut taken = taken();
        if taken.get(&server) == Some(&at) {
            taken.remove(&server);
        }
    }
    Ok(taken().is_empty())
}

/// Goes on telling the launcher, after the game left the server, on a thread of its own until it answered.
fn send_taken_later(link: Link, counter: Arc<AtomicU64>, mut failed: bool) {
    if TELLS_LATER.swap(true, Ordering::AcqRel) {
        return;
    }
    let told = std::thread::Builder::new()
        .name("romevi-screenshot-notice".into())
        .spawn(move || {
            let since = Instant::now();
            while !send_taken(&link, &counter, &mut failed) {
                std::thread::sleep(if since.elapsed() < TELL_LATER_WHILE {
                    ASK_EVERY
                } else {
                    TELL_LATER_EVERY
                });
            }
            TELLS_LATER.store(false, Ordering::Release);
        });
    if told.is_err() {
        TELLS_LATER.store(false, Ordering::Release);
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
        .spawn(move || run(link, counter, &flag))
        .ok();
    Stop { stop, worker }
}

fn run(link: Link, counter: Arc<AtomicU64>, stop: &AtomicBool) {
    let mut failed = false;
    while !stop.load(Ordering::Relaxed) {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        hear(link.request(n, &Request::Permissions), Instant::now());
        send_taken(&link, &counter, &mut failed);
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            send_running(&link, &counter);
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    // Once more while the launcher still has the game on this server.
    send_taken(&link, &counter, &mut failed);
    send_running(&link, &counter);
    clear();
    // One without a key would be put down to the next server.
    taken().remove("");
    if !taken().is_empty() {
        send_taken_later(link, counter, failed);
    }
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
        let said = json!({ "allowed": list(allowed), "answered": list(answered) });
        hear(Ok(said), Instant::now());
    }

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        clear();
        alone
    }

    #[test]
    fn a_launcher_that_answers_no_more_allows_nothing_until_it_does() {
        const MAP: &str = "https://map.example.com";
        let _alone = alone();
        let start = Instant::now();
        let said =
            || Ok(json!({ "allowed": [{ "kind": SCREENSHOTS }, { "kind": "site", "what": MAP }] }));
        hear(said(), start);
        // One answer that does not come changes nothing yet.
        let soon = start + LOST_AFTER / 2;
        hear(Err(launcher::Error::Protocol), soon);
        look(soon);
        assert_eq!(standing_at(SCREENSHOTS, soon), Standing::Allowed);
        // The question may hang for longer than that: the answer is too old all the same.
        let gone = start + LOST_AFTER;
        assert_eq!(standing_at(SCREENSHOTS, gone), Standing::Unknown);
        look(gone);
        assert!(!holds() && sites(&[MAP.to_owned()]).is_empty());
        look(gone);
        // It answers again.
        hear(said(), Instant::now());
        assert_eq!(standing(SCREENSHOTS), Standing::Allowed);
        assert_eq!(sites(&[MAP.to_owned()]), [MAP]);
        clear();
    }

    #[test]
    fn a_screenshot_is_told_with_its_server_until_the_launcher_answered() {
        let _alone = alone();
        taken().clear();
        let start = Instant::now();
        assert!(tell_taken(start, |_, _| panic!("nothing to tell")).unwrap());
        let on = |key: &str| hear(Ok(json!({ "key": key })), Instant::now());
        on("first");
        took_at(start);
        assert!(tell_taken(start, |_, _| Err(launcher::Error::Protocol)).is_err());
        // The player goes on to another server, which takes one too; then the launcher answers again.
        clear();
        assert!(!holds(), "nothing of the first server counts for the next");
        on("second");
        let later = start + Duration::from_secs(60);
        took_at(later);
        let mut told = Vec::new();
        assert!(
            tell_taken(later, |server, ago| {
                told.push((server, ago));
                Ok(Value::Null)
            })
            .unwrap()
        );
        assert_eq!(told, [("first".to_owned(), 60), ("second".to_owned(), 0)]);
        // Another is taken while the launcher answers.
        took_at(later);
        let after = later + Duration::from_secs(1);
        assert!(
            !tell_taken(after, |_, _| {
                took_at(after);
                Ok(Value::Null)
            })
            .unwrap()
        );
        assert!(tell_taken(after, |_, _| Ok(Value::Null)).unwrap());
        clear();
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
        hear(map_only(), Instant::now());
        assert_eq!(sites(&listed), [MAP]);
        assert!(holds());
        hear(Err(launcher::Error::Protocol), Instant::now());
        assert_eq!(sites(&listed), [MAP], "not answered this once");
        let none = json!({ "allowed": [{ "kind": "site" }], "answered": [] });
        hear(Ok(none), Instant::now());
        assert!(sites(&listed).is_empty(), "taken back");
        // The switch to another server.
        hear(map_only(), Instant::now());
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
        // "Only this time" taken back: the launcher keeps nothing of it, but they were asked.
        heard(&[], &[]);
        let not_allowed = Standing::Refused(Refusal::NotAllowed);
        assert_eq!(standing(SCREENSHOTS), not_allowed);
        clear();
        heard(&[], &[]);
        assert_eq!(standing(SCREENSHOTS), Standing::Refused(Refusal::NotAsked));
        clear();
    }
}

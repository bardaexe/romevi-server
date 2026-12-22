// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's consent to a server's pages reaching sites on the web (`ui_sites`).
//!
//! A page is given only the sites the player allowed for this server ([`allowed`]); every other
//! address stays refused by the page host. The launcher keeps the answers on the player's PC, per
//! server and site, and lists them in its Settings › Privacy, where the player can take one
//! back. The game asks it about every few seconds (`site-consent`, answered with this server's
//! name and the sites allowed and refused) and asks the player about each site not decided yet
//! with a page of the framework's own ([`PAGE`]). The player's click there is the only answer:
//! the prompt's id is random, made here and never sent to the server
//! ([`romevi_nui::consent`]), and what the server sends to the framework's own pages is dropped
//! on the way in (`crate::pages::files`). The answer goes to the launcher (`site-answer`), one
//! site at a time.
//!
//! An older launcher refuses `site-consent`: no site is allowed then, and the game says so once
//! in its log.

use crate::{
    pages::host::Builtin,
    platform::launcher::{self, Link, Request},
};
use romevi_nui::consent::{Answer, Consent, PROMPT_ID_BYTES, Prompt};
use romevi_session::packet::{ToClient, ToServer};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-sites";
/// How often the launcher is asked: a yes taken back there stops the site within this.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// The steps each wait of [`ASK_EVERY`] is cut into, to see a stop sooner.
const WAIT_STEPS: u32 = 10;
/// The longest server name shown.
const MAX_SERVER: usize = 100;

/// The HTTP statuses the page's callbacks answer with.
const STATUS_OK: u16 = 200;
const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_NOT_FOUND: u16 = 404;
const STATUS_CONFLICT: u16 = 409;

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(
        "index.html",
        include_bytes!("../../assets/site-consent.html"),
    )],
    sites: Vec::new,
};

#[derive(Default)]
struct State {
    consent: Consent,
    /// Every site this server's pages list, by resource.
    listed: BTreeMap<String, Vec<String>>,
    /// The server's name as the launcher lists it.
    server: String,
    /// Answers given here, for the launcher: a site and whether it is allowed.
    answers: VecDeque<(String, Answer)>,
    /// The launcher keeps the answers: without it, nothing is allowed.
    kept: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// Of `sites` (a page of `resource`'s lists them), those it may reach now; the list is kept, so
/// the player is asked about the rest.
pub(crate) fn allowed(resource: &str, sites: &[String]) -> Vec<String> {
    with(|state| {
        if sites.is_empty() {
            state.listed.remove(resource);
        } else {
            state.listed.insert(resource.to_owned(), sites.to_vec());
        }
        if state.kept {
            state.consent.allowed(sites)
        } else {
            Vec::new()
        }
    })
}

/// The game left the server: what the player answered for it, the question that is open and the
/// answers the launcher does not have yet are forgotten, and the question's page goes. Another
/// server's pages reach no site until the player allowed it for that server.
pub(crate) fn clear() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::pages::host::remove_builtin(RESOURCE);
}

/// Whether anything of a server's sites is kept.
pub(crate) fn holds() -> bool {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.as_ref().is_some_and(|state| {
        state.kept
            || !state.listed.is_empty()
            || !state.answers.is_empty()
            || state.consent.open().is_some()
    })
}

/// The resource's page went: its sites are not asked about.
pub(crate) fn forget(resource: &str) {
    with(|state| {
        state.listed.remove(resource);
    });
}

fn listed(state: &State) -> BTreeSet<String> {
    state.listed.values().flatten().cloned().collect()
}

/// What the launcher said to `site-consent`.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    server: String,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    refused: Vec<String>,
}

fn answers_of(heard: &Heard) -> BTreeMap<String, Answer> {
    let refused = heard.refused.iter().map(|site| (site, Answer::Refused));
    let allowed = heard.allowed.iter().map(|site| (site, Answer::Allowed));
    // A site in both lists is refused.
    allowed
        .chain(refused)
        .map(|(site, answer)| (site.clone(), answer))
        .collect()
}

/// A fresh prompt id: random bytes as hex. None when the system gives no random bytes.
fn prompt_id() -> Option<String> {
    let mut bytes = [0u8; PROMPT_ID_BYTES];
    getrandom::fill(&mut bytes).ok()?;
    Some(hex::encode(bytes))
}

fn say(data: Value) {
    crate::pages::host::deliver(ToClient::NuiMessage {
        resource: RESOURCE.into(),
        data,
    });
}

fn focus(on: bool) {
    crate::pages::host::deliver(ToClient::NuiFocus {
        resource: RESOURCE.into(),
        focus: on,
        cursor: on,
    });
}

fn shown(prompt: &Prompt, server: &str) -> Value {
    json!({ "id": prompt.id, "server": server, "sites": prompt.sites })
}

/// Take the launcher's answer: whether the sites allowed changed (the pages are shown again);
/// none when the launcher does not keep the answers (an older one).
fn hear(heard: Result<Value, launcher::Error>) -> Option<bool> {
    match heard {
        Ok(value) => {
            let heard: Heard = serde_json::from_value(value).unwrap_or_default();
            Some(with(|state| {
                state.kept = true;
                state.server = heard.server.chars().take(MAX_SERVER).collect();
                state.consent.heard(answers_of(&heard))
            }))
        }
        Err(launcher::Error::Refused(_)) => None,
        // Not answered this time: asked again.
        Err(_) => Some(false),
    }
}

/// Ask the player about the sites not decided yet, when no prompt is open.
fn ask_player() {
    let Some(id) = prompt_id() else { return };
    let Some((prompt, server)) = with(|state| {
        if !state.kept {
            return None;
        }
        let listed = listed(state);
        state
            .consent
            .ask(&listed, id)
            .map(|prompt| (prompt, state.server.clone()))
    }) else {
        return;
    };
    if !crate::pages::host::show_builtin(&PAGE) {
        tracing::info!("sites: pages cannot be shown here; no site is allowed");
        with(|state| state.consent.close());
        return;
    }
    tracing::info!(
        "sites: the player is asked about {} site(s) on the web",
        prompt.sites.len()
    );
    say(json!({ "type": "show", "prompt": shown(&prompt, &server) }));
    focus(true);
}

/// The page's answer: `{id, allow}`, `allow` the sites the player allowed (the others asked about
/// are refused), or null when they closed it.
#[derive(Debug, Deserialize)]
struct Answered {
    id: String,
    allow: Option<BTreeSet<String>>,
}

/// From the session thread: whether the page's call is the prompt's (then it is answered here,
/// never sent to the server).
pub(crate) fn take_callback(callback: &ToServer) -> bool {
    let ToServer::NuiCallback {
        resource,
        name,
        id,
        body,
    } = callback
    else {
        return false;
    };
    if resource != RESOURCE {
        return false;
    }
    let (status, reply) = match name.as_str() {
        "ready" => (
            STATUS_OK,
            json!({ "prompt": with(|state| state.consent.open().map(|prompt| shown(prompt, &state.server))) }),
        ),
        "answer" => match serde_json::from_value::<Answered>(body.clone()) {
            Ok(answered) => answer(&answered),
            Err(_) => (STATUS_BAD_REQUEST, json!({ "error": "not an answer" })),
        },
        _ => (
            STATUS_NOT_FOUND,
            json!({ "error": "not a callback of this page" }),
        ),
    };
    crate::pages::host::deliver(ToClient::NuiReply {
        id: *id,
        status,
        body: reply,
    });
    true
}

fn answer(answered: &Answered) -> (u16, Value) {
    let open = with(|state| state.consent.open().is_some_and(|p| p.id == answered.id));
    if !open {
        return (
            STATUS_CONFLICT,
            json!({ "error": "that prompt is not open" }),
        );
    }
    let given = with(|state| state.consent.answer(&answered.id, answered.allow.as_ref()));
    focus(false);
    if let Some(answers) = given {
        let allowed = answers.iter().any(|(_, said)| *said == Answer::Allowed);
        with(|state| state.answers.extend(answers));
        if allowed {
            crate::pages::host::reshow_with_sites();
        }
    }
    (STATUS_OK, json!({}))
}

/// Asks the launcher about the sites while the game is on the server; [`Stop`] ends it.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-site-consent".into())
        .spawn(move || run(&link, &counter, &flag))
        .ok();
    Stop { stop, worker }
}

/// Tell the launcher the answers given here, one site at a time. One it did not hear waits for
/// the next round; a site whose answer it does not keep is not reached.
fn send_answers(link: &Link, counter: &AtomicU64) {
    while let Some((site, said)) = with(|state| state.answers.pop_front()) {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        let request = Request::SiteAnswer {
            site: site.clone(),
            allow: said == Answer::Allowed,
        };
        match link.request(n, &request) {
            Ok(_) => with(|state| state.consent.kept(&site)),
            Err(launcher::Error::Refused(why)) => {
                tracing::warn!("sites: the launcher does not keep the answer about {site} ({why})");
                if with(|state| state.consent.not_kept(&site)) {
                    crate::pages::host::reshow_with_sites();
                }
            }
            Err(error) => {
                tracing::warn!("sites: the launcher did not hear an answer ({error})");
                with(|state| state.answers.push_front((site, said)));
                return;
            }
        }
    }
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        send_answers(link, counter);
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        match hear(link.request(n, &Request::SiteConsent)) {
            Some(true) => crate::pages::host::reshow_with_sites(),
            Some(false) => {}
            None => {
                tracing::info!(
                    "sites: this launcher keeps no answers for sites on the web; pages reach none"
                );
                break;
            }
        }
        ask_player();
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    clear();
}

/// Ends the asking when finished or dropped; the page goes.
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

    /// Held by each test that lists sites or answers: the state is the game run's.
    pub(crate) static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_site_the_launcher_lists_twice_is_refused() {
        let heard = Heard {
            server: "Leaf City".into(),
            allowed: vec![
                "https://a.example.com".into(),
                "https://b.example.com".into(),
            ],
            refused: vec!["https://b.example.com".into()],
        };
        let answers = answers_of(&heard);
        assert_eq!(answers["https://a.example.com"], Answer::Allowed);
        assert_eq!(answers["https://b.example.com"], Answer::Refused);
    }

    #[test]
    fn prompt_ids_are_random_and_full_length() {
        let (a, b) = (prompt_id().unwrap(), prompt_id().unwrap());
        assert_eq!(a.len(), PROMPT_ID_BYTES * 2);
        assert_ne!(a, b);
    }

    /// Nothing the player allowed on one server counts on the next: not the sites, not the open
    /// question, not an answer the launcher does not have yet.
    #[test]
    fn a_switch_takes_a_server_s_sites_and_its_open_question_away() {
        const MAP: &str = "https://map.example.com";
        const RADIO: &str = "https://radio.example.com";
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let page = "a_switch_takes_a_server_s_sites";
        let sites = [MAP.to_owned(), RADIO.to_owned()];
        // Server A: the map is allowed, and the player is being asked about the radio.
        assert!(allowed(page, &sites).is_empty());
        let answer_a = json!({ "server": "A", "allowed": [MAP] });
        assert_eq!(hear(Ok(answer_a)), Some(true));
        assert_eq!(allowed(page, &sites), [MAP]);
        let asked = prompt_id().unwrap();
        let prompt = with(|state| {
            let listed = listed(state);
            state.consent.ask(&listed, asked.clone())
        });
        assert_eq!(prompt.unwrap().sites, [RADIO]);
        with(|state| state.answers.push_back((MAP.into(), Answer::Allowed)));
        assert!(holds());

        // The switch.
        clear();
        assert!(!holds());

        // Server B lists the same sites: none, before the launcher answered and after.
        assert!(allowed(page, &sites).is_empty());
        assert_eq!(hear(Ok(json!({ "server": "B" }))), Some(false));
        assert!(allowed(page, &sites).is_empty());
        // The answer to A's question comes late: refused, also while B's question is open.
        let late = Answered {
            id: asked,
            allow: Some([RADIO.to_owned()].into()),
        };
        assert_eq!(answer(&late).0, STATUS_CONFLICT);
        let fresh = prompt_id().unwrap();
        with(|state| {
            let listed = listed(state);
            assert!(state.consent.ask(&listed, fresh).is_some());
        });
        assert_eq!(answer(&late).0, STATUS_CONFLICT);
        with(|state| assert!(state.answers.is_empty()));
        assert!(allowed(page, &sites).is_empty());
        clear();
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The profile prompt in the game. A server's script asks for some of the player's ROME VI
//! profile (`GetPlayerProfile`, romevi-server `profiles.rs`); for a field the player has not
//! decided for that server, the portal opens a request and the player is asked, in the launcher
//! and in the game at once. An answer in either settles both.
//!
//! The launcher holds the prompt: the server names the request on the launcher's lease, and the
//! launcher reads it from the portal (the server's name as the portal lists it, the fields). The
//! game asks the launcher about once a second (`profile-prompt`) and shows what it says on a page
//! of the framework's own ([`PAGE`], drawn by the pages' host like a resource's page), with the
//! mouse, in the words the launcher sends in the player's language. The player's answer goes to
//! the launcher (`profile-answer`), which sends it to the portal and closes its own prompt. A
//! prompt the launcher no longer lists (answered there, or expired) leaves the game's screen.
//!
//! An older launcher refuses `profile-prompt`: the game stops asking, and says nothing. No
//! profile value passes here: only the server's name, the fields' names and the words.

use crate::{
    pages::host::Builtin,
    platform::launcher::{self, Link, Request},
};
use romevi_session::packet::{ToClient, ToServer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-profile";
/// The fields a server may ask for.
const FIELDS: [&str; 6] = [
    "avatar",
    "username",
    "nickname",
    "email",
    "about",
    "screenshots",
];
/// How often the launcher is asked.
const ASK_EVERY: Duration = Duration::from_secs(1);
/// The most prompts remembered as answered here.
const REMEMBERED: usize = 16;

/// The longest request id, server name, text key and text a prompt may carry, and the longest
/// it may stay open, in seconds.
const MAX_ID: usize = 64;
const MAX_SERVER: usize = 100;
const MAX_TEXT_KEY: usize = 32;
const MAX_TEXT: usize = 600;
const MAX_EXPIRES_IN: u64 = 600;

/// The HTTP statuses the page's callbacks answer with.
const STATUS_OK: u16 = 200;
const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_NOT_FOUND: u16 = 404;
const STATUS_CONFLICT: u16 = 409;

/// The steps each wait of [`ASK_EVERY`] is cut into, to see a stop sooner.
const WAIT_STEPS: u32 = 10;

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(
        "index.html",
        include_bytes!("../../assets/profile-prompt.html"),
    )],
    sites: Vec::new,
};

/// A prompt, as the launcher gives it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Prompt {
    /// The portal's request id.
    pub id: String,
    /// The server's name as the portal lists it.
    pub server: String,
    /// The fields the player is asked about.
    pub fields: Vec<String>,
    /// Seconds left to answer.
    #[serde(default)]
    pub expires_in: u64,
    /// The words to show, by key, in the launcher's language (the page has English for any
    /// left out).
    #[serde(default)]
    pub text: BTreeMap<String, String>,
    /// The language reads right to left.
    #[serde(default)]
    pub rtl: bool,
}

/// A prompt the game can show: a request id, a name, known fields, words of a sane length.
fn prompt_of(value: &Value) -> Option<Prompt> {
    let mut prompt: Prompt = serde_json::from_value(value.clone()).ok()?;
    let id_ok = !prompt.id.is_empty()
        && prompt.id.len() <= MAX_ID
        && prompt
            .id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-');
    if !id_ok
        || prompt.fields.is_empty()
        || prompt.fields.iter().any(|f| !FIELDS.contains(&f.as_str()))
    {
        return None;
    }
    prompt.server = prompt.server.chars().take(MAX_SERVER).collect();
    prompt
        .text
        .retain(|key, text| key.len() <= MAX_TEXT_KEY && text.len() <= MAX_TEXT);
    prompt.expires_in = prompt.expires_in.min(MAX_EXPIRES_IN);
    Some(prompt)
}

/// The player's answer, given on the page.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Answer {
    id: String,
    #[serde(default)]
    share: Vec<String>,
    #[serde(default)]
    never_ask: bool,
    #[serde(default)]
    dismiss: bool,
}

#[derive(Default)]
struct State {
    /// The prompt on screen.
    shown: Option<Prompt>,
    /// Answers given here, for the launcher.
    answers: VecDeque<Answer>,
    /// Prompts answered here: not shown again while the launcher still lists them.
    answered: VecDeque<String>,
}

static STATE: Mutex<State> = Mutex::new(State {
    shown: None,
    answers: VecDeque::new(),
    answered: VecDeque::new(),
});

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    work(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// What to do with the launcher's answer to `profile-prompt`.
#[derive(Debug, PartialEq)]
enum Next {
    Show(Prompt),
    Hide,
    Stay,
    /// The launcher does not know the request (an older one): stop asking.
    Stop,
}

fn next(state: &State, heard: Result<Value, launcher::Error>) -> Next {
    let shown = state.shown.as_ref().map(|prompt| prompt.id.as_str());
    let gone = || {
        if shown.is_some() {
            Next::Hide
        } else {
            Next::Stay
        }
    };
    match heard {
        Ok(value) => match value.get("prompt") {
            None | Some(Value::Null) => gone(),
            Some(prompt) => match prompt_of(prompt) {
                Some(prompt) if state.answered.contains(&prompt.id) => gone(),
                Some(prompt) if shown == Some(prompt.id.as_str()) => Next::Stay,
                Some(prompt) => Next::Show(prompt),
                None => gone(),
            },
        },
        Err(launcher::Error::Refused(_)) => Next::Stop,
        // Not answered this time (busy, or a request numbered out of turn): asked again.
        Err(_) => Next::Stay,
    }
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

fn show(prompt: Prompt) {
    if !crate::pages::host::show_builtin(&PAGE) {
        tracing::info!("profile prompt: pages cannot be shown here; the launcher asks the player");
        with(|state| state.shown = Some(prompt));
        return;
    }
    tracing::info!(
        "profile prompt: the player is asked about {} field(s)",
        prompt.fields.len()
    );
    say(json!({ "type": "show", "prompt": prompt }));
    focus(true);
    with(|state| state.shown = Some(prompt));
}

fn hide() {
    with(|state| state.shown = None);
    say(json!({ "type": "hide" }));
    focus(false);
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
        // The page is ready: the prompt shown before it was, if any.
        "ready" => (
            STATUS_OK,
            json!({ "prompt": with(|state| state.shown.clone()) }),
        ),
        "answer" => match serde_json::from_value::<Answer>(body.clone()) {
            Ok(answer) => {
                let taken = with(|state| {
                    if state.shown.as_ref().map(|p| &p.id) != Some(&answer.id) {
                        return false;
                    }
                    state.shown = None;
                    state.answered.push_back(answer.id.clone());
                    while state.answered.len() > REMEMBERED {
                        state.answered.pop_front();
                    }
                    state.answers.push_back(answer);
                    true
                });
                if taken {
                    focus(false);
                    (STATUS_OK, json!({}))
                } else {
                    (
                        STATUS_CONFLICT,
                        json!({ "error": "that prompt is not open" }),
                    )
                }
            }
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

/// Asks the launcher about prompts while the game is on the server; [`Stop`] ends it.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-profile-prompt".into())
        .spawn(move || run(&link, &counter, &flag))
        .ok();
    Stop { stop, worker }
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        // Answers given here first, so the launcher closes its own prompt.
        while let Some(answer) = with(|state| state.answers.pop_front()) {
            let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
            let sent = link.request(
                n,
                &Request::ProfileAnswer {
                    id: answer.id,
                    share: answer.share,
                    never_ask: answer.never_ask,
                    dismiss: answer.dismiss,
                },
            );
            if let Err(error) = sent {
                tracing::warn!("profile prompt: the launcher did not take the answer ({error})");
            }
        }
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        let heard = link.request(n, &Request::ProfilePrompt);
        match with(|state| next(state, heard)) {
            Next::Show(prompt) => show(prompt),
            Next::Hide => hide(),
            Next::Stay => {}
            Next::Stop => {
                tracing::debug!("profile prompt: this launcher does not show them in the game");
                break;
            }
        }
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    with(|state| {
        state.shown = None;
        state.answers.clear();
    });
    crate::pages::host::remove_builtin(RESOURCE);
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
mod tests {
    use super::*;

    fn prompt(id: &str) -> Value {
        json!({ "id": id, "server": "Leaf City RP", "fields": ["nickname", "email"], "expires_in": 118,
            "text": { "title": "Profil teilen?" }, "rtl": false })
    }

    fn state(shown: Option<&str>, answered: &[&str]) -> State {
        State {
            shown: shown.map(|id| prompt_of(&prompt(id)).unwrap()),
            answers: VecDeque::new(),
            answered: answered.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    #[test]
    fn the_launchers_prompt_is_shown_once_and_goes_when_it_does() {
        let a = "0193b7d2-aaaa-7000-8000-000000000001";
        let b = "0193b7d2-aaaa-7000-8000-000000000002";
        // A new prompt is shown, with the launcher's words.
        let Next::Show(shown) = next(&state(None, &[]), Ok(json!({ "prompt": prompt(a) }))) else {
            panic!("not shown");
        };
        assert_eq!(shown.server, "Leaf City RP");
        assert_eq!(shown.text["title"], "Profil teilen?");
        // The same one again: nothing to do.
        assert_eq!(
            next(&state(Some(a), &[]), Ok(json!({ "prompt": prompt(a) }))),
            Next::Stay
        );
        // Another one takes its place.
        assert!(matches!(
            next(&state(Some(a), &[]), Ok(json!({ "prompt": prompt(b) }))),
            Next::Show(p) if p.id == b
        ));
        // Answered in the launcher, or expired: it goes.
        assert_eq!(
            next(&state(Some(a), &[]), Ok(json!({ "prompt": null }))),
            Next::Hide
        );
        assert_eq!(
            next(&state(None, &[]), Ok(json!({ "prompt": null }))),
            Next::Stay
        );
        // Answered here, and still listed while the launcher passes the answer on: not again.
        assert_eq!(
            next(&state(None, &[a]), Ok(json!({ "prompt": prompt(a) }))),
            Next::Stay
        );
    }

    #[test]
    fn an_older_launcher_stops_the_asking_and_a_missed_answer_changes_nothing() {
        let a = "0193b7d2-aaaa-7000-8000-000000000001";
        assert_eq!(
            next(
                &state(None, &[]),
                Err(launcher::Error::Refused(
                    "The launcher did not understand the game.".into()
                ))
            ),
            Next::Stop
        );
        assert_eq!(
            next(&state(Some(a), &[]), Err(launcher::Error::Protocol)),
            Next::Stay
        );
    }

    #[test]
    fn only_a_sane_prompt_is_shown() {
        let good = prompt("0193b7d2-aaaa-7000-8000-000000000001");
        assert!(prompt_of(&good).is_some());
        for broken in [
            json!({ "id": "", "server": "x", "fields": ["nickname"] }),
            json!({ "id": "<script>", "server": "x", "fields": ["nickname"] }),
            json!({ "id": "ab-1", "server": "x", "fields": [] }),
            json!({ "id": "ab-1", "server": "x", "fields": ["password"] }),
            json!({ "id": "ab-1", "fields": ["nickname"] }),
        ] {
            assert!(prompt_of(&broken).is_none(), "{broken}");
        }
        let long = json!({ "id": "ab-1", "server": "n".repeat(500), "fields": ["about"], "expires_in": 99999 });
        let long = prompt_of(&long).unwrap();
        assert_eq!((long.server.len(), long.expires_in), (100, 600));
    }

    #[test]
    fn the_pages_answer_is_taken_here_for_the_prompt_shown_only() {
        let a = "0193b7d2-aaaa-7000-8000-000000000001";
        let callback = |name: &str, body: Value| ToServer::NuiCallback {
            resource: RESOURCE.into(),
            name: name.into(),
            id: 7,
            body,
        };
        // Another resource's call is not the prompt's.
        assert!(!take_callback(&ToServer::NuiCallback {
            resource: "hud".into(),
            name: "answer".into(),
            id: 1,
            body: Value::Null,
        }));
        with(|state| *state = super::tests::state(Some(a), &[]));
        // An answer for another prompt changes nothing.
        assert!(take_callback(&callback(
            "answer",
            json!({ "id": "ab-2", "share": [] })
        )));
        assert!(with(
            |state| state.shown.is_some() && state.answers.is_empty()
        ));
        // The prompt shown: its answer waits for the launcher, and the prompt goes.
        assert!(take_callback(&callback(
            "answer",
            json!({ "id": a, "share": ["nickname"], "never_ask": true, "dismiss": false })
        )));
        with(|state| {
            assert!(state.shown.is_none());
            assert_eq!(
                state.answers.pop_front(),
                Some(Answer {
                    id: a.into(),
                    share: vec!["nickname".into()],
                    never_ask: true,
                    dismiss: false,
                })
            );
            assert!(state.answered.contains(&a.to_owned()));
            *state = State::default();
        });
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's consent to this server's captures, carried out: the framework's own prompt
//! ([`PAGE`]) and the launcher's thread.
//!
//! The launcher keeps the answers on the player's PC, per server and kind, and lists them in its
//! Settings › Privacy, where the player can take one back. The game asks it every
//! [`ASK_EVERY`] (`capture-consent`) and tells it each answer given here (`capture-answer`). The
//! player's click on the prompt is the only answer: the prompt's id is random, made here and
//! never sent to the server, and what the server sends to the framework's own pages is dropped
//! on the way in (`crate::pages::files`). An older launcher refuses `capture-consent`: nothing
//! is allowed then.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_nui::consent::PROMPT_ID_BYTES;
use romevi_session::capture::Kind;
use romevi_session::packet::{ToClient, ToServer};
use serde::Deserialize;
use serde_json::{Value, json};

use super::consent::{ARM_AFTER, Answer, Consent, Decision, Kept, Prompt, Want};
use crate::pages::host::Builtin;
use crate::platform::launcher::{self, Link, Request};

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-capture";
/// How often the launcher is asked: a yes taken back there ends a recording within this.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// The steps each wait of [`ASK_EVERY`] is cut into, to see a stop and a late prompt sooner.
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
        include_bytes!("../../../assets/capture-prompt.html"),
    )],
    sites: Vec::new,
};

#[derive(Default)]
struct State {
    consent: Consent,
    /// The server's name as the launcher lists it.
    server: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut State) -> T) -> T {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// A capture of `kind` asked for (`id` is the caller's): what becomes of it now. One that waits
/// is decided later ([`decided`]); the player is asked at once when no prompt is open.
pub(crate) fn want(kind: Kind, id: u64, resource: &str, reason: &str) -> Decision {
    let want = Want {
        kind,
        id,
        resource: resource.to_owned(),
        reason: reason.to_owned(),
    };
    let decision = with(|state| state.consent.want(want));
    if decision == Decision::Waiting {
        ask_player(Instant::now());
    }
    decision
}

/// What was decided for the captures of `kind` that waited, taken.
pub(crate) fn decided(kind: Kind) -> Vec<(Want, Decision)> {
    with(|state| state.consent.decided(kind))
}

/// Whether a capture of `kind` is allowed by an answer the launcher keeps now.
pub(crate) fn allows(kind: Kind) -> bool {
    with(|state| state.consent.allows(kind))
}

/// The server's name as the launcher lists it (its address before the launcher answered).
pub(crate) fn server_name() -> String {
    with(|state| state.server.clone())
}

/// The game left the server: what the player answered for it, the question open and what
/// waits are forgotten, and the prompt goes.
pub(crate) fn clear() {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    super::sign::clear();
    crate::pages::host::remove_builtin(RESOURCE);
}

/// Whether anything of a server's captures is held.
pub(crate) fn holds() -> bool {
    let state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.as_ref().is_some_and(|state| state.consent.holds())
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

/// What the page shows of `prompt`.
fn shown(prompt: &Prompt, server: &str) -> Value {
    json!({
        "id": prompt.id,
        "server": server,
        "kind": prompt.want.kind.name(),
        "resource": prompt.want.resource,
        "reason": prompt.want.reason,
        "armAfterMs": ARM_AFTER.as_millis() as u64,
    })
}

/// Ask the player about the next capture waiting, when no prompt is open.
fn ask_player(now: Instant) {
    let Some(id) = prompt_id() else { return };
    let Some((prompt, server)) = with(|state| {
        let server = state.server.clone();
        state.consent.ask(id, now).map(|prompt| (prompt, server))
    }) else {
        return;
    };
    if !crate::pages::host::show_builtin(&PAGE) {
        tracing::info!("capture: pages cannot be shown here; the capture is not allowed");
        with(|state| state.consent.not_shown());
        return;
    }
    tracing::info!(
        "capture: the player is asked about {} for {}",
        prompt.want.kind.name(),
        prompt.want.resource
    );
    say(json!({ "type": "show", "prompt": shown(&prompt, &server) }));
    focus(true);
}

/// The page's answer: `{id, answer}`, `answer` one of `allow`, `once`, `refuse`, `never`, or
/// null when the player closed it (as `refuse`).
#[derive(Debug, Deserialize)]
struct Answered {
    id: String,
    answer: Option<String>,
}

fn answer_of(word: Option<&str>) -> Option<Answer> {
    match word {
        Some("allow") => Some(Answer::Allow),
        Some("once") => Some(Answer::Once),
        Some("refuse") | None => Some(Answer::Refuse { never_ask: false }),
        Some("never") => Some(Answer::Refuse { never_ask: true }),
        Some(_) => None,
    }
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
            Ok(answered) => answer(&answered, Instant::now()),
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

fn answer(answered: &Answered, now: Instant) -> (u16, Value) {
    let Some(given) = answer_of(answered.answer.as_deref()) else {
        return (STATUS_BAD_REQUEST, json!({ "error": "not an answer" }));
    };
    if !with(|state| state.consent.answer(&answered.id, given, now)) {
        return (
            STATUS_CONFLICT,
            json!({ "error": "that prompt is not open or not ready" }),
        );
    }
    focus(false);
    ask_player(now);
    (STATUS_OK, json!({}))
}

/// What the launcher said to `capture-consent`.
#[derive(Debug, Default, Deserialize)]
struct Heard {
    #[serde(default)]
    server: String,
    #[serde(default)]
    allowed: Vec<String>,
    #[serde(default)]
    refused: Vec<String>,
    #[serde(default)]
    never_ask: Vec<String>,
}

fn kinds(names: &[String]) -> std::collections::BTreeSet<Kind> {
    names.iter().filter_map(|name| Kind::of(name)).collect()
}

/// The answers the launcher keeps; a kind both allowed and refused is refused.
fn kept_of(heard: &Heard) -> Kept {
    let refused = kinds(&heard.refused);
    let allowed = kinds(&heard.allowed)
        .difference(&refused)
        .copied()
        .collect();
    let never_ask = kinds(&heard.never_ask)
        .intersection(&refused)
        .copied()
        .collect();
    Kept {
        allowed,
        refused,
        never_ask,
    }
}

/// Take the launcher's answer; false when it keeps no answers (an older one).
fn hear(heard: Result<Value, launcher::Error>) -> bool {
    match heard {
        Ok(value) => {
            let heard: Heard = serde_json::from_value(value).unwrap_or_default();
            with(|state| {
                state.server = heard.server.chars().take(MAX_SERVER).collect();
                let revoked = state.consent.heard(kept_of(&heard));
                for kind in revoked {
                    tracing::info!("capture: the player took {} back", kind.name());
                }
            });
            true
        }
        Err(launcher::Error::Refused(_)) => {
            with(|state| state.consent.unkept());
            false
        }
        // Not answered this time: asked again.
        Err(_) => true,
    }
}

/// Tell the launcher the answers given here, one kind at a time. One it did not hear waits for
/// the next round.
fn send_answers(link: &Link, counter: &AtomicU64) {
    while let Some((kind, allow, never_ask)) = with(|state| state.consent.next_answer()) {
        let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
        let request = Request::CaptureAnswer {
            kind: kind.name().to_owned(),
            allow,
            never_ask,
        };
        if let Err(error) = link.request(n, &request) {
            tracing::warn!("capture: the launcher did not keep an answer ({error})");
            return;
        }
    }
}

/// Asks the launcher about the captures while the game is on the server; [`Stop`] ends it.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-capture-consent".into())
        .spawn(move || run(&link, &counter, &flag))
        .ok();
    Stop { stop, worker }
}

fn run(link: &Link, counter: &AtomicU64, stop: &AtomicBool) {
    let mut kept = true;
    while !stop.load(Ordering::Relaxed) {
        if kept {
            send_answers(link, counter);
            let n = counter.fetch_add(1, Ordering::AcqRel) + 1;
            kept = hear(link.request(n, &Request::CaptureConsent));
            if !kept {
                tracing::info!("capture: this launcher keeps no answers; no capture is allowed");
            }
        }
        for _ in 0..WAIT_STEPS {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let now = Instant::now();
            if with(|state| state.consent.expire(now)) {
                say(json!({ "type": "hide" }));
                focus(false);
            }
            ask_player(now);
            std::thread::sleep(ASK_EVERY / WAIT_STEPS);
        }
    }
    clear();
}

/// Ends the asking when finished or dropped; the prompt goes.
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

    /// Held by each test that uses the captures' state: it is the game run's.
    pub(crate) static ALONE: Mutex<()> = Mutex::new(());

    /// As if the launcher said it keeps `allowed` and `never_ask` (refused) for a fresh server.
    pub(crate) fn heard(allowed: &[Kind], never_ask: &[Kind]) {
        clear();
        let names = |kinds: &[Kind]| kinds.iter().map(|kind| kind.name()).collect::<Vec<_>>();
        let answer = json!({ "server": "Leaf City", "allowed": names(allowed),
            "refused": names(never_ask), "never_ask": names(never_ask) });
        assert!(hear(Ok(answer)));
    }

    #[test]
    fn the_launchers_lists_are_read_and_a_kind_in_two_is_refused() {
        let heard = Heard {
            server: "Leaf City".into(),
            allowed: vec!["screenshots".into(), "screen".into(), "camera".into()],
            refused: vec!["screen".into(), "microphone".into()],
            never_ask: vec!["microphone".into(), "screenshots".into()],
        };
        let kept = kept_of(&heard);
        assert_eq!(kept.allowed, [Kind::Screenshots].into());
        assert_eq!(kept.refused, [Kind::Microphone, Kind::Screen].into());
        assert_eq!(
            kept.never_ask,
            [Kind::Microphone].into(),
            "only a refused kind"
        );
    }

    #[test]
    fn the_pages_words_are_answers_and_closing_refuses() {
        assert_eq!(answer_of(Some("allow")), Some(Answer::Allow));
        assert_eq!(answer_of(Some("once")), Some(Answer::Once));
        assert_eq!(answer_of(None), Some(Answer::Refuse { never_ask: false }));
        assert_eq!(
            answer_of(Some("never")),
            Some(Answer::Refuse { never_ask: true })
        );
        assert_eq!(answer_of(Some("yes")), None);
    }

    #[test]
    fn prompt_ids_are_random_and_full_length() {
        let (a, b) = (prompt_id().unwrap(), prompt_id().unwrap());
        assert_eq!(a.len(), PROMPT_ID_BYTES * 2);
        assert_ne!(a, b);
    }
}

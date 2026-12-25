// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `GetPlayerProfile` on the server: the scripts' calls, asked of the portal and answered.
//!
//! A call names a player and some of their profile fields. The server sends the player's portal
//! account (their sign-in ticket proved it) with the fields to the portal, with its license
//! (`POST /api/v1/game/profiles`). The portal answers from the player's decisions for this
//! server; for a field the player has not decided, it opens a request the player is asked about.
//! The request's id goes to the player's launcher in the lease's answers (`profile_asks`,
//! identity/launcher); the launcher reads the request from the portal, shows it, and the game
//! shows it too; the player's answer goes from the launcher to the portal. Here the portal is
//! asked every [`POLL_EVERY`] how the open requests stand (`POST /api/v1/game/profiles/poll`),
//! and each is answered once the portal says it is settled: answered, or expired after two
//! minutes.
//!
//! What cannot be asked is answered at once with every field refused: no portal (no license), a
//! player without an account, or the portal's refusal. A launcher that did not say on its lease
//! that it shows prompts (an older one) gets none: the portal answers from the stored decisions.
//! One call per player is with the portal at a time; the next waits for its answer, so a second
//! call sees what the player decided in the first.
//!
//! Profile values are never logged.

use super::client::{Portal, PortalError};
use crate::identity::auth::names::unmarked;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How often the portal is asked about the requests the players are deciding.
pub(crate) const POLL_EVERY: Duration = Duration::from_secs(2);
/// The longest a player is given to answer: the portal's two minutes, which it says, capped.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);
/// After the player's time, how long the portal is still asked before the call is refused.
const GRACE: Duration = Duration::from_secs(15);
/// The most calls waiting to be sent; more are refused at once.
const QUEUED: usize = 1024;
/// The most calls sent to the portal in one turn of the worker.
const SENT_PER_TURN: usize = 32;
/// The most requests one poll asks about (the portal's own limit).
const POLLED_AT_ONCE: usize = 64;
/// The longest request id the portal sends.
const MAX_REQUEST_ID: usize = 64;

/// What the portal is asked; the portal's client, or a stand-in in tests.
pub(crate) trait Source {
    /// `POST /api/v1/game/profiles`.
    fn ask(&self, account: &str, fields: &[String], prompt: bool) -> Result<Value, PortalError>;
    /// `POST /api/v1/game/profiles/poll`.
    fn poll(&self, ids: &[String]) -> Result<Value, PortalError>;
}

impl Source for Portal {
    fn ask(&self, account: &str, fields: &[String], prompt: bool) -> Result<Value, PortalError> {
        self.ask_profile(account, fields, prompt)
    }

    fn poll(&self, ids: &[String]) -> Result<Value, PortalError> {
        self.poll_profiles(ids)
    }
}

/// One script call.
#[derive(Clone, Debug)]
pub(crate) struct Call {
    /// The player's server id.
    pub player: u64,
    /// The script's call id (`romevi_script` `Runtime::profile_result`).
    pub id: u64,
    pub fields: Vec<String>,
    /// The player's portal account; none without a sign-in.
    pub account: Option<String>,
    /// The player's launcher shows prompts (it said so on its lease).
    pub prompt: bool,
    /// The values of fields the server already holds (the names a join ticket proved, which
    /// every server gets): these fields are never asked of the portal.
    pub known: Map<String, Value>,
}

/// The answer to a call: the fields shared, with their values. Every other field it asked for
/// is refused.
#[derive(Debug, PartialEq)]
pub(crate) struct Answer {
    pub player: u64,
    pub id: u64,
    pub profile: Map<String, Value>,
    /// The portal could not be reached, and why: `player:GetProfile`'s promise rejects
    /// (`GetPlayerProfile` gets everything refused, as for any other failure).
    pub unreachable: Option<String>,
}

struct Waiting {
    call: Call,
    /// When it is refused if the portal has not settled it.
    until: Instant,
}

#[derive(Default)]
struct Book {
    queued: VecDeque<Call>,
    /// Calls whose player is being asked, by the portal's request id.
    asking: BTreeMap<String, Waiting>,
    /// Answers for the resources.
    done: Vec<Answer>,
    polled: Option<Instant>,
    /// The values a call's answer gets beside the portal's, by player and call id.
    known: BTreeMap<(u64, u64), Map<String, Value>>,
}

/// The calls and their answers. The resource host hands calls in ([`Broker::ask`]) and takes
/// answers out ([`Broker::take_done`]); a worker with the portal does the rest ([`Broker::step`]).
#[derive(Default)]
pub(crate) struct Broker {
    book: Mutex<Book>,
    /// A portal is there to ask.
    online: AtomicBool,
}

/// The permission among the fields: shared, its value is `''` (the portal may answer `true`).
const SCREENSHOTS: &str = "screenshots";

/// The names among the fields.
const NAMES: [&str; 2] = ["username", "nickname"];

/// The shared fields of a portal answer: strings only (a permission granted as `true` is `''`),
/// nothing else; the names as a join ticket's are taken ([`unmarked`]).
fn shared(value: &Value) -> Map<String, Value> {
    value
        .as_object()
        .map(|profile| {
            profile
                .iter()
                .filter_map(|(field, value)| {
                    let value = match value {
                        Value::Bool(true) if field == SCREENSHOTS => Value::String(String::new()),
                        Value::String(name) if NAMES.contains(&field.as_str()) => {
                            Value::String(unmarked(name))
                        }
                        Value::String(_) => value.clone(),
                        _ => return None,
                    };
                    romevi_script::profiles::FIELDS
                        .contains(&field.as_str())
                        .then(|| (field.clone(), value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The answer to `call` when asking the portal failed with `error`, which is logged: every
/// field refused, and why the portal could not be reached when it could not.
fn failed(call: &Call, error: PortalError) -> Answer {
    match &error {
        PortalError::Refused { code, .. } if code == "not_on_server" => debug!(
            "profile",
            "the portal does not see player {} on this server; their profile is not shared",
            call.player
        ),
        _ => warn!(
            "profile",
            "asking the portal for player {}'s profile failed: {error}", call.player
        ),
    }
    let unreachable = matches!(error, PortalError::Unavailable(_)).then(|| error.to_string());
    Answer {
        player: call.player,
        id: call.id,
        profile: Map::new(),
        unreachable,
    }
}

/// The id of the request the portal opened for the player, when it opened one: up to
/// [`MAX_REQUEST_ID`] hex digits and dashes.
fn request_id(reply: &Value) -> Option<&str> {
    reply
        .get("request")
        .and_then(|r| r.get("id"))
        .and_then(Value::as_str)
        .filter(|id| {
            id.len() <= MAX_REQUEST_ID && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
        })
}

impl Broker {
    /// A portal answers from now on (the server runs with a license).
    pub(crate) fn go_online(&self) {
        self.online.store(true, Ordering::Release);
    }

    /// A script's call. Answered at once (with what the server holds, every other field
    /// refused) when nothing is left to ask or nothing can be asked.
    pub(crate) fn ask(&self, mut call: Call) {
        let Ok(mut book) = self.book.lock() else {
            return;
        };
        let known = std::mem::take(&mut call.known);
        call.fields.retain(|field| !known.contains_key(field));
        let answered_here = |book: &mut Book, call: &Call, known: Map<String, Value>| {
            book.done.push(Answer {
                player: call.player,
                id: call.id,
                profile: known,
                unreachable: None,
            });
        };
        if call.fields.is_empty() || !self.online.load(Ordering::Acquire) || call.account.is_none()
        {
            answered_here(&mut book, &call, known);
            return;
        }
        if book.queued.len() >= QUEUED {
            warn!(
                "profile",
                "too many profile requests wait for the portal; one for player {} is refused",
                call.player
            );
            answered_here(&mut book, &call, known);
            return;
        }
        if !known.is_empty() {
            book.known.insert((call.player, call.id), known);
        }
        book.queued.push_back(call);
    }

    /// The answers ready for the scripts.
    pub(crate) fn take_done(&self) -> Vec<Answer> {
        let Ok(mut book) = self.book.lock() else {
            return Vec::new();
        };
        let mut done = std::mem::take(&mut book.done);
        for answer in &mut done {
            if let Some(known) = book.known.remove(&(answer.player, answer.id))
                && answer.unreachable.is_none()
            {
                answer.profile.extend(known);
            }
        }
        done
    }

    /// The portal's requests the player is being asked about now, for their launcher.
    pub(crate) fn asks_for(&self, player: u64) -> Vec<String> {
        self.book
            .lock()
            .map(|book| {
                book.asking
                    .iter()
                    .filter(|(_, waiting)| waiting.call.player == player)
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One turn of the worker: send the calls that may go, ask how the open requests stand
    /// (every [`POLL_EVERY`]), and refuse those the portal never settled.
    pub(crate) fn step(&self, source: &dyn Source, now: Instant) {
        // Calls whose player has none with the portal, oldest first.
        let sendable: Vec<Call> = {
            let Ok(mut book) = self.book.lock() else {
                return;
            };
            let mut busy: Vec<u64> = book.asking.values().map(|w| w.call.player).collect();
            let mut picked = Vec::new();
            let mut kept = VecDeque::new();
            while let Some(call) = book.queued.pop_front() {
                if picked.len() < SENT_PER_TURN && !busy.contains(&call.player) {
                    busy.push(call.player);
                    picked.push(call);
                } else {
                    kept.push_back(call);
                }
            }
            book.queued = kept;
            picked
        };
        for call in sendable {
            self.send(source, call, now);
        }
        self.poll(source, now);
    }

    fn send(&self, source: &dyn Source, call: Call, now: Instant) {
        let account = call.account.clone().unwrap_or_default();
        let answer = source.ask(&account, &call.fields, call.prompt);
        let Ok(mut book) = self.book.lock() else {
            return;
        };
        let reply = match answer {
            Ok(reply) => reply,
            Err(error) => {
                book.done.push(failed(&call, error));
                return;
            }
        };
        match request_id(&reply) {
            Some(id) => {
                let within = reply["request"]["expires_in"]
                    .as_u64()
                    .map_or(ANSWER_WITHIN, Duration::from_secs)
                    .min(ANSWER_WITHIN);
                debug!(
                    "profile",
                    "player {} is asked about {} in their launcher",
                    call.player,
                    reply["request"]["fields"].as_array().map_or(0, Vec::len)
                );
                // The player needs a moment: the first poll comes one interval later.
                if book
                    .polled
                    .is_none_or(|at| now.saturating_duration_since(at) >= POLL_EVERY)
                {
                    book.polled = Some(now);
                }
                book.asking.insert(
                    id.to_owned(),
                    Waiting {
                        call,
                        until: now + within + GRACE,
                    },
                );
            }
            None => book.done.push(Answer {
                player: call.player,
                id: call.id,
                profile: shared(&reply["profile"]),
                unreachable: None,
            }),
        }
    }

    fn poll(&self, source: &dyn Source, now: Instant) {
        let ids: Vec<String> = {
            let Ok(mut book) = self.book.lock() else {
                return;
            };
            // The portal never settled these: refused.
            let late: Vec<String> = book
                .asking
                .iter()
                .filter(|(_, waiting)| waiting.until <= now)
                .map(|(id, _)| id.clone())
                .collect();
            for id in late {
                if let Some(waiting) = book.asking.remove(&id) {
                    book.done.push(Answer {
                        player: waiting.call.player,
                        id: waiting.call.id,
                        profile: Map::new(),
                        unreachable: None,
                    });
                }
            }
            if book.asking.is_empty()
                || book
                    .polled
                    .is_some_and(|at| now.saturating_duration_since(at) < POLL_EVERY)
            {
                return;
            }
            book.polled = Some(now);
            book.asking.keys().cloned().collect()
        };
        for chunk in ids.chunks(POLLED_AT_ONCE) {
            let Ok(reply) = source.poll(chunk) else {
                // Asked again at the next poll; refused when its time is up.
                continue;
            };
            let listed: BTreeMap<String, &Value> = reply["requests"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r)))
                        .collect()
                })
                .unwrap_or_default();
            let Ok(mut book) = self.book.lock() else {
                return;
            };
            for id in chunk {
                let profile = match listed.get(id) {
                    Some(request) if request["status"] == "pending" => continue,
                    Some(request) => shared(&request["profile"]),
                    // Not this server's, or gone: nothing to share.
                    None => Map::new(),
                };
                if let Some(waiting) = book.asking.remove(id) {
                    book.done.push(Answer {
                        player: waiting.call.player,
                        id: waiting.call.id,
                        profile,
                        unreachable: None,
                    });
                }
            }
        }
    }
}

impl Portal {
    /// Some of a player's profile fields, as they decided for this server; with `prompt`, the
    /// portal may open a request the player is asked about.
    pub fn ask_profile(
        &self,
        account: &str,
        fields: &[String],
        prompt: bool,
    ) -> Result<Value, PortalError> {
        self.post_json(
            "/api/v1/game/profiles",
            &json!({ "instance_id": self.instance(), "account": account, "fields": fields, "prompt": prompt }),
        )
    }

    /// How the requests `ids` stand.
    pub fn poll_profiles(&self, ids: &[String]) -> Result<Value, PortalError> {
        self.post_json(
            "/api/v1/game/profiles/poll",
            &json!({ "instance_id": self.instance(), "ids": ids }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The portal's answers, in turn, and what it was asked.
    #[derive(Default)]
    struct Fake {
        asks: Mutex<VecDeque<Result<Value, PortalError>>>,
        polls: Mutex<VecDeque<Result<Value, PortalError>>>,
        asked: Mutex<Vec<(String, Vec<String>, bool)>>,
        polled: Mutex<Vec<Vec<String>>>,
    }

    impl Source for Fake {
        fn ask(
            &self,
            account: &str,
            fields: &[String],
            prompt: bool,
        ) -> Result<Value, PortalError> {
            self.asked
                .lock()
                .unwrap()
                .push((account.to_owned(), fields.to_vec(), prompt));
            self.asks
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(PortalError::Unavailable("no answer".into())))
        }

        fn poll(&self, ids: &[String]) -> Result<Value, PortalError> {
            self.polled.lock().unwrap().push(ids.to_vec());
            self.polls
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err(PortalError::Unavailable("no answer".into())))
        }
    }

    fn call(player: u64, id: u64, fields: &[&str]) -> Call {
        Call {
            player,
            id,
            fields: fields.iter().map(|f| (*f).to_owned()).collect(),
            account: Some(format!("0193b7d2-0000-7000-8000-00000000000{player}")),
            prompt: true,
            known: Map::new(),
        }
    }

    fn answer(player: u64, id: u64, profile: Value) -> Answer {
        Answer {
            player,
            id,
            profile: profile.as_object().unwrap().clone(),
            unreachable: None,
        }
    }

    #[test]
    fn nothing_to_ask_is_answered_at_once_with_everything_refused() {
        let broker = Broker::default();
        // No portal (no license).
        broker.ask(call(1, 10, &["email"]));
        assert_eq!(broker.take_done(), [answer(1, 10, json!({}))]);
        broker.go_online();
        // No account.
        broker.ask(Call {
            account: None,
            ..call(2, 11, &["nickname"])
        });
        assert_eq!(broker.take_done(), [answer(2, 11, json!({}))]);
    }

    #[test]
    fn an_unreachable_portal_says_so_and_a_refusal_does_not() {
        let broker = Broker::default();
        broker.go_online();
        let portal = Fake::default();
        portal
            .asks
            .lock()
            .unwrap()
            .push_back(Err(PortalError::Refused {
                status: 403,
                code: "not_on_server".into(),
                message: "not here".into(),
            }));
        broker.ask(call(1, 10, &["email"]));
        broker.step(&portal, Instant::now());
        assert_eq!(broker.take_done(), [answer(1, 10, json!({}))]);
        // No answer queued: the fake is unreachable.
        broker.ask(call(2, 11, &["email"]));
        broker.step(&portal, Instant::now());
        let done = broker.take_done();
        assert_eq!(done.len(), 1);
        assert!(done[0].profile.is_empty());
        assert_eq!(
            done[0].unreachable.as_deref(),
            Some("the portal is unreachable: no answer")
        );
    }

    #[test]
    fn stored_decisions_answer_without_waiting_and_only_with_strings() {
        let broker = Broker::default();
        broker.go_online();
        let portal = Fake::default();
        portal.asks.lock().unwrap().push_back(Ok(json!({
            "profile": { "nickname": "Leaf", "password": "x", "about": 7 },
            "refused": ["email"],
            "request": null
        })));
        broker.ask(Call {
            prompt: false,
            ..call(3, 12, &["nickname", "email"])
        });
        let now = Instant::now();
        broker.step(&portal, now);
        assert_eq!(
            broker.take_done(),
            [answer(3, 12, json!({ "nickname": "Leaf" }))]
        );
        assert_eq!(
            portal.asked.lock().unwrap()[0],
            (
                "0193b7d2-0000-7000-8000-000000000003".into(),
                vec!["nickname".into(), "email".into()],
                false
            )
        );
        assert!(portal.polled.lock().unwrap().is_empty());
    }

    #[test]
    fn a_name_from_the_portal_brings_no_marks_of_the_game() {
        let profile = json!({ "nickname": "~b~Leaf", "username": "leaf", "about": "3~5" });
        let taken = json!({ "nickname": "-b-Leaf", "username": "leaf", "about": "3~5" });
        assert_eq!(Value::Object(shared(&profile)), taken);
    }

    #[test]
    fn a_player_being_asked_is_named_to_their_launcher_until_the_portal_settles_it() {
        let broker = Broker::default();
        broker.go_online();
        let portal = Fake::default();
        portal.asks.lock().unwrap().extend([
            Ok(json!({ "profile": {}, "refused": ["nickname"],
                "request": { "id": "0193b7d2-aaaa-7000-8000-000000000001", "fields": ["nickname"], "expires_in": 120 } })),
            Ok(json!({ "profile": { "nickname": "Leaf" }, "refused": [], "request": null })),
        ]);
        broker.ask(call(4, 20, &["nickname"]));
        // The same player's next call waits for the first.
        broker.ask(call(4, 21, &["nickname"]));
        let start = Instant::now();
        broker.step(&portal, start);
        assert_eq!(portal.asked.lock().unwrap().len(), 1);
        assert_eq!(broker.asks_for(4), ["0193b7d2-aaaa-7000-8000-000000000001"]);
        assert!(broker.asks_for(5).is_empty());
        assert!(broker.take_done().is_empty());

        // Not polled before an interval passed; pending at the first poll, done at the next.
        portal.polls.lock().unwrap().extend([
            Ok(json!({ "requests": [{ "id": "0193b7d2-aaaa-7000-8000-000000000001", "status": "pending" }] })),
            Ok(json!({ "requests": [{ "id": "0193b7d2-aaaa-7000-8000-000000000001", "status": "done",
                "profile": { "nickname": "Leaf" }, "refused": [] }] })),
        ]);
        broker.step(&portal, start + Duration::from_millis(100));
        broker.step(&portal, start + Duration::from_millis(200));
        assert!(portal.polled.lock().unwrap().is_empty());
        broker.step(&portal, start + POLL_EVERY);
        broker.step(&portal, start + POLL_EVERY + Duration::from_millis(100));
        assert_eq!(portal.polled.lock().unwrap().len(), 1);
        assert!(broker.take_done().is_empty());
        broker.step(&portal, start + POLL_EVERY * 2 + Duration::from_millis(100));
        assert_eq!(
            broker.take_done(),
            [answer(4, 20, json!({ "nickname": "Leaf" }))]
        );
        assert!(broker.asks_for(4).is_empty());
        // Then the second call goes, and gets the stored decision.
        broker.step(&portal, start + POLL_EVERY * 2 + Duration::from_millis(300));
        assert_eq!(
            broker.take_done(),
            [answer(4, 21, json!({ "nickname": "Leaf" }))]
        );
    }

    #[test]
    fn unsettled_requests_are_refused_in_time_and_failures_are_refusals() {
        let broker = Broker::default();
        broker.go_online();
        let portal = Fake::default();
        portal.asks.lock().unwrap().extend([
            Ok(json!({ "profile": {}, "request": { "id": "aa-1", "fields": ["about"], "expires_in": 9999 } })),
            Ok(json!({ "profile": {}, "request": { "id": "bb-2", "fields": ["about"], "expires_in": 120 } })),
            Err(PortalError::Refused {
                status: 403,
                code: "not_on_server".into(),
                message: "this player is not on this server".into(),
            }),
        ]);
        broker.ask(call(1, 1, &["about"]));
        broker.ask(call(2, 2, &["about"]));
        broker.ask(call(3, 3, &["about"]));
        let start = Instant::now();
        broker.step(&portal, start);
        assert_eq!(broker.take_done(), [answer(3, 3, json!({}))]);
        // The portal cannot be reached: still waiting...
        broker.step(&portal, start + Duration::from_secs(60));
        assert!(broker.take_done().is_empty());
        // ... a request the portal no longer lists is refused ...
        portal.polls.lock().unwrap().push_back(Ok(
            json!({ "requests": [{ "id": "aa-1", "status": "pending" }] }),
        ));
        broker.step(&portal, start + Duration::from_secs(70));
        assert_eq!(broker.take_done(), [answer(2, 2, json!({}))]);
        // ... and one it never settles is refused after the player's two minutes (capped) and the
        // grace.
        broker.step(
            &portal,
            start + ANSWER_WITHIN + GRACE - Duration::from_secs(1),
        );
        assert!(broker.take_done().is_empty());
        broker.step(&portal, start + ANSWER_WITHIN + GRACE);
        assert_eq!(broker.take_done(), [answer(1, 1, json!({}))]);
    }

    #[test]
    fn the_names_every_server_gets_are_answered_without_the_portal() {
        let broker = Broker::default();
        broker.go_online();
        let portal = Fake::default();
        let known = json!({ "username": "autumn", "nickname": "Autumn Leaf" });
        let with_known = |id: u64, fields: &[&str]| Call {
            known: known.as_object().unwrap().clone(),
            ..call(1, id, fields)
        };
        // Only the proved names asked for: answered at once, the portal never asked.
        broker.ask(with_known(1, &["username", "nickname"]));
        assert_eq!(broker.take_done(), [answer(1, 1, known.clone())]);
        assert!(portal.asked.lock().unwrap().is_empty());
        // With a field the player decides: only that one goes to the portal, and the answer
        // carries both.
        portal.asks.lock().unwrap().push_back(Ok(
            json!({ "profile": { "email": "a@b.c" }, "refused": [], "request": null }),
        ));
        broker.ask(with_known(2, &["username", "email"]));
        broker.step(&portal, Instant::now());
        assert_eq!(portal.asked.lock().unwrap()[0].1, ["email"]);
        let done = broker.take_done();
        assert_eq!(done[0].profile["username"], "autumn");
        assert_eq!(done[0].profile["email"], "a@b.c");
    }
}

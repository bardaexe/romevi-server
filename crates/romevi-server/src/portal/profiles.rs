// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:GetProfile` on the server: the scripts' calls, asked of the portal and answered.
//!
//! A call names a player and some of their profile fields. The server sends the player's portal
//! account (their sign-in ticket proved it) with the fields to the portal, with its license
//! (`POST /api/v1/game/profiles`). The portal answers from the player's decisions for this server,
//! which their launcher asked them for before they joined; a field they did not decide is refused.
//! Nobody is asked while playing.
//!
//! What cannot be asked is answered at once with every field refused: no portal (no license), a
//! player without an account, or the portal's refusal.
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
};

/// The most calls waiting to be sent; more are refused at once.
const QUEUED: usize = 1024;
/// The most calls sent to the portal in one turn of the worker.
const SENT_PER_TURN: usize = 32;

/// What the portal is asked; the portal's client, or a stand-in in tests.
pub(crate) trait Source {
    /// `POST /api/v1/game/profiles`.
    fn ask(&self, account: &str, fields: &[String]) -> Result<Value, PortalError>;
}

impl Source for Portal {
    fn ask(&self, account: &str, fields: &[String]) -> Result<Value, PortalError> {
        self.ask_profile(account, fields)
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

#[derive(Default)]
struct Book {
    queued: VecDeque<Call>,
    /// Answers for the resources.
    done: Vec<Answer>,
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

    /// One turn of the worker: the calls that may go are sent, oldest first, and answered.
    pub(crate) fn step(&self, source: &dyn Source) {
        let calls: Vec<Call> = {
            let Ok(mut book) = self.book.lock() else {
                return;
            };
            let count = book.queued.len().min(SENT_PER_TURN);
            book.queued.drain(..count).collect()
        };
        for call in calls {
            let account = call.account.clone().unwrap_or_default();
            let answer = match source.ask(&account, &call.fields) {
                Ok(reply) => Answer {
                    player: call.player,
                    id: call.id,
                    profile: shared(&reply["profile"]),
                    unreachable: None,
                },
                Err(error) => failed(&call, error),
            };
            if let Ok(mut book) = self.book.lock() {
                book.done.push(answer);
            }
        }
    }
}

impl Portal {
    /// Some of a player's profile fields, as they decided for this server. The portal is told not to
    /// ask the player (`prompt`).
    pub fn ask_profile(&self, account: &str, fields: &[String]) -> Result<Value, PortalError> {
        let instance = self.instance();
        self.post_json(
            "/api/v1/game/profiles",
            &json!({ "instance_id": instance, "account": account, "fields": fields, "prompt": false }),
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
        asked: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl Source for Fake {
        fn ask(&self, account: &str, fields: &[String]) -> Result<Value, PortalError> {
            let asked = (account.to_owned(), fields.to_vec());
            self.asked.lock().unwrap().push(asked);
            self.asks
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
        broker.step(&portal);
        assert_eq!(broker.take_done(), [answer(1, 10, json!({}))]);
        // No answer queued: the fake is unreachable.
        broker.ask(call(2, 11, &["email"]));
        broker.step(&portal);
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
        broker.ask(call(3, 12, &["nickname", "email"]));
        broker.step(&portal);
        assert_eq!(
            broker.take_done(),
            [answer(3, 12, json!({ "nickname": "Leaf" }))]
        );
        assert_eq!(
            portal.asked.lock().unwrap()[0],
            (
                "0193b7d2-0000-7000-8000-000000000003".into(),
                vec!["nickname".into(), "email".into()]
            )
        );
    }

    #[test]
    fn a_name_from_the_portal_brings_no_marks_of_the_game() {
        let profile = json!({ "nickname": "~b~Leaf", "username": "leaf", "about": "3~5" });
        let taken = json!({ "nickname": "-b-Leaf", "username": "leaf", "about": "3~5" });
        assert_eq!(Value::Object(shared(&profile)), taken);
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
        broker.step(&portal);
        assert_eq!(portal.asked.lock().unwrap()[0].1, ["email"]);
        let done = broker.take_done();
        assert_eq!(done[0].profile["username"], "autumn");
        assert_eq!(done[0].profile["email"], "a@b.c");
    }
}

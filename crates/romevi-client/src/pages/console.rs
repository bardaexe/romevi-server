// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The field a player types the server's RCON password into (`romevi_session::console`): a page
//! of the framework's own, opened when the server asks. What is typed goes from the page to this
//! module and to the server's own code over the encrypted connection, and nowhere else: no
//! resource, no in-game function and no log line is given it.

use std::sync::{Mutex, MutexGuard, PoisonError};

use romevi_session::console::{ANNOUNCED, MAX_PASSWORD, SignIn, Typed};
use romevi_session::packet::{ToClient, ToServer};
use serde_json::{Value, json};

use crate::pages::host::{self, Builtin, remove_builtin, reshow_builtin};

/// The page's name: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-console";
/// The most calls of the page kept until the session's thread takes them.
const MOST_CALLS: usize = 8;

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(
        "index.html",
        include_bytes!("../../assets/console-sign-in.html"),
    )],
    sites: Vec::new,
    in_phone: false,
};

/// What the page called.
enum Call {
    /// It is loaded, and hears what it was told before again.
    Ready,
    Typed(Typed),
    Close,
}

#[derive(Default)]
struct State {
    /// The server was told that this game can open the field, or that it cannot.
    told: bool,
    /// The opening the server waits for an answer to.
    ask: Option<String>,
    /// The page is shown, and what it was last told.
    words: Option<Value>,
    calls: Vec<Call>,
}

/// What is done with the page, once the state is let go.
#[derive(Debug, Default, PartialEq)]
struct Steps {
    show: bool,
    focus: Option<bool>,
    words: Option<Value>,
    remove: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl State {
    /// What the server said: the field opens, or its sign-in is over.
    fn hear(&mut self, packet: ToClient) -> Steps {
        let (words, focus) = match packet {
            ToClient::ConsoleAsk { ask, left } => {
                self.ask = Some(ask);
                (json!({ "action": "open", "left": left }), true)
            }
            ToClient::ConsoleTold { result, seconds } => {
                // Late words for a field the player closed.
                if self.words.is_none() {
                    return Steps::default();
                }
                self.ask = None;
                match result {
                    // The player has the keyboard back at once.
                    SignIn::Done => (json!({ "action": "done" }), false),
                    SignIn::Locked => (json!({ "action": "locked", "seconds": seconds }), true),
                    SignIn::Late => (json!({ "action": "late" }), true),
                }
            }
            _ => return Steps::default(),
        };
        let show = self.words.replace(words.clone()).is_none();
        Steps {
            show,
            focus: Some(focus),
            words: Some(words),
            remove: false,
        }
    }

    /// What the page called: the steps it leads to, and what the server is told.
    fn answer(&mut self, call: Call) -> (Steps, Option<ToServer>) {
        match call {
            Call::Ready => {
                let steps = Steps {
                    focus: self.words.is_some().then_some(true),
                    words: self.words.clone(),
                    ..Steps::default()
                };
                (steps, None)
            }
            Call::Typed(password) => {
                let said = self
                    .ask
                    .take()
                    .map(|ask| ToServer::ConsoleSignIn { ask, password });
                (Steps::default(), said)
            }
            Call::Close => {
                self.ask = None;
                let steps = Steps {
                    remove: self.words.take().is_some(),
                    ..Steps::default()
                };
                (steps, None)
            }
        }
    }
}

impl Steps {
    fn take(self) {
        if self.show && !reshow_builtin(&PAGE) {
            tracing::warn!("console: the password field cannot be shown here");
        }
        if let Some(focus) = self.focus {
            host::deliver(ToClient::NuiFocus {
                resource: RESOURCE.to_owned(),
                focus,
                cursor: focus,
            });
        }
        if let Some(data) = self.words {
            host::deliver(ToClient::NuiMessage {
                resource: RESOURCE.to_owned(),
                data,
            });
        }
        if self.remove {
            remove_builtin(RESOURCE);
        }
    }
}

/// Take a packet from the server; given back when it is not this module's.
pub(crate) fn deliver(packet: ToClient) -> Option<ToClient> {
    if !matches!(
        packet,
        ToClient::ConsoleAsk { .. } | ToClient::ConsoleTold { .. }
    ) {
        return Some(packet);
    }
    let steps = held().get_or_insert_with(State::default).hear(packet);
    steps.take();
    None
}

/// The page called the framework: from the thread that hears the host.
pub(crate) fn called(name: &str, mut body: Value) {
    let call = match name {
        "ready" => Call::Ready,
        "close" => Call::Close,
        "send" => {
            let Some(Value::String(typed)) = body.get_mut("password").map(Value::take) else {
                return;
            };
            // The page takes no more letters than this; a letter may be more than a byte.
            let typed = if typed.len() > MAX_PASSWORD {
                String::new()
            } else {
                typed
            };
            Call::Typed(Typed::new(typed))
        }
        _ => return,
    };
    if let Some(state) = held().as_mut()
        && state.calls.len() < MOST_CALLS
    {
        state.calls.push(call);
    }
}

/// What the server is told, from the session's thread: that this game can open the field, once,
/// and what the player typed.
pub(crate) fn said() -> Vec<ToServer> {
    let mut said = Vec::new();
    let mut steps = Vec::new();
    {
        let mut held = held();
        let state = held.get_or_insert_with(State::default);
        if !state.told
            && crate::platform::features::current()
                .is_some_and(|features| features.system(ANNOUNCED))
        {
            state.told = true;
            let shows = host::possible();
            said.push(ToServer::ConsoleSupport { shows });
        }
        for call in std::mem::take(&mut state.calls) {
            let (step, packet) = state.answer(call);
            steps.push(step);
            said.extend(packet);
        }
    }
    steps.into_iter().for_each(Steps::take);
    said
}

/// The session ended, or starts over: the field goes, and the next server is told anew.
pub(crate) fn clear() {
    let shown = held().take().is_some_and(|state| state.words.is_some());
    if shown {
        remove_builtin(RESOURCE);
    }
}

/// Whether the field is still open.
pub(crate) fn holds() -> bool {
    held().as_ref().is_some_and(|state| state.words.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(name: &str, left: Option<u32>) -> ToClient {
        ToClient::ConsoleAsk {
            ask: name.into(),
            left,
        }
    }

    fn typed(text: &str) -> Call {
        Call::Typed(Typed::new(text.into()))
    }

    #[test]
    fn an_opening_is_answered_once() {
        let mut state = State::default();
        assert_eq!(state.answer(typed("nobody asked")).1, None);
        let steps = state.hear(ask("a1", None));
        assert!(steps.show && steps.focus == Some(true));
        let answer = state.answer(typed("seven lazy otters")).1;
        let wanted = ToServer::ConsoleSignIn {
            ask: "a1".into(),
            password: Typed::new("seven lazy otters".into()),
        };
        assert_eq!(answer, Some(wanted));
        assert_eq!(state.answer(typed("again")).1, None);
        // A wrong one: the same page opens again for another.
        let steps = state.hear(ask("a2", Some(4)));
        assert!(!steps.show);
        assert_eq!(steps.words, Some(json!({ "action": "open", "left": 4 })));
        assert!(state.answer(typed("other")).1.is_some());
    }

    #[test]
    fn the_keyboard_is_the_player_s_again_once_signed_in() {
        let mut state = State::default();
        state.hear(ask("a1", None));
        let done = ToClient::ConsoleTold {
            result: SignIn::Done,
            seconds: 0,
        };
        assert_eq!(state.hear(done.clone()).focus, Some(false));
        assert!(state.answer(Call::Close).0.remove);
        // Words that come after the field went open nothing.
        assert_eq!(state.hear(done), Steps::default());
    }

    #[test]
    fn a_page_that_loads_late_hears_what_it_was_told() {
        let mut state = State::default();
        assert_eq!(state.answer(Call::Ready).0, Steps::default());
        state.hear(ask("a1", None));
        let steps = state.answer(Call::Ready).0;
        assert_eq!(steps.focus, Some(true));
        assert_eq!(steps.words, Some(json!({ "action": "open", "left": null })));
    }

    #[test]
    fn only_the_console_s_packets_are_taken() {
        let other = ToClient::NuiReply {
            id: 1,
            status: 200,
            body: Value::Null,
        };
        assert!(deliver(other).is_some());
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own page that asks the player before the server's files are downloaded while
//! the game plays: the question is the assets thread's ([`crate::assets::consent`]), shown here
//! each turn while it is open, with the launcher's words in the player's language. The player's
//! click is the only answer: the prompt's id is random and never sent to the server, and what
//! the server sends to the framework's own pages is dropped on the way in
//! (`crate::pages::files`).

use crate::assets::consent::{self, Choice, Prompt};
use crate::pages::host::Builtin;
use romevi_session::packet::{ToClient, ToServer};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Mutex;

/// The page's name, as a resource's would be: one no resource takes.
pub(crate) const RESOURCE: &str = "__romevi-assets";

/// The HTTP statuses the page's callbacks answer with.
const STATUS_OK: u16 = 200;
const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_NOT_FOUND: u16 = 404;
const STATUS_CONFLICT: u16 = 409;

static PAGE: Builtin = Builtin {
    resource: RESOURCE,
    files: &[(
        "index.html",
        include_bytes!("../../assets/assets-consent.html"),
    )],
    sites: Vec::new,
};

/// The id of the question the page shows now.
static SHOWN: Mutex<Option<String>> = Mutex::new(None);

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

fn shown(prompt: &Prompt) -> Value {
    json!({
        "id": prompt.id,
        "server": prompt.name,
        "total": prompt.question.total,
        "missing": prompt.question.missing,
        "files": prompt.question.files,
        "text": prompt.text,
    })
}

/// The game leaves the server: its question and the page go.
pub(crate) fn clear() {
    consent::begin();
    *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    crate::pages::host::remove_builtin(RESOURCE);
}

/// Whether a question of a server is open or on screen.
pub(crate) fn holds() -> bool {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    shown || consent::open().is_some()
}

/// Each turn: the page shows the question the assets thread holds open, and goes when it is
/// settled (here, in the launcher's window, or by the player's standing answer).
pub(crate) fn turn() {
    let open = consent::open();
    let mut shown_now = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if open.as_ref().map(|prompt| &prompt.id) == shown_now.as_ref() {
        return;
    }
    match open {
        Some(prompt) => {
            if !crate::pages::host::show_builtin(&PAGE) {
                return;
            }
            say(json!({ "type": "show", "prompt": shown(&prompt) }));
            focus(true);
            *shown_now = Some(prompt.id);
        }
        None => {
            say(json!({ "type": "hide" }));
            focus(false);
            *shown_now = None;
        }
    }
}

/// The page's answer: `{id, choice}`, `choice` one of `once`, `remember` and `not_now`.
#[derive(Debug, Deserialize)]
struct Answered {
    id: String,
    choice: Choice,
}

/// From the session thread: whether the page's call is this page's (then it is answered here,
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
            json!({ "prompt": consent::open().as_ref().map(shown) }),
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
    // The page is gone from the screen with the click, whether its question was still open or not.
    focus(false);
    if consent::answered(&answered.id, answered.choice) {
        (STATUS_OK, json!({}))
    } else {
        (
            STATUS_CONFLICT,
            json!({ "error": "that prompt is not open" }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_names_its_prompt_and_one_of_the_three_choices() {
        let answered: Answered =
            serde_json::from_value(json!({ "id": "ab12", "choice": "not_now" })).unwrap();
        assert_eq!(answered.choice, Choice::NotNow);
        assert!(
            serde_json::from_value::<Answered>(json!({ "id": "ab12", "choice": "always" }))
                .is_err()
        );
        // No question is open: the answer is refused.
        assert_eq!(answer(&answered).0, STATUS_CONFLICT);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's natives queued on the session thread, run once a frame, and their answers.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

use romevi_game::image::Image;
use romevi_session::packet::ToServer;
use serde_json::Value;

use crate::game::natives::{described, execute};
use crate::world::registry::{player_ped, shared_local};

use super::trace::TRACE;

/// Calls kept for the next frames; more are refused.
const QUEUED: usize = 2048;
/// Calls run in one frame.
const PER_FRAME: usize = 256;
/// Answers kept for the session thread.
const ANSWERS: usize = 4096;

/// Who asked, when a server does not say (one from before resources were named).
pub(crate) const SERVER: &str = "a resource of the server";

pub(crate) struct Request {
    pub(crate) id: u64,
    pub(crate) name: String,
    pub(crate) args: Vec<Value>,
    pub(crate) resource: Option<String>,
}

static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
static ANSWERED: Mutex<VecDeque<ToServer>> = Mutex::new(VecDeque::new());

fn answer(id: u64, outcome: Result<Vec<Value>, String>) {
    // `id` 0: the server wants no answer.
    if id == 0 {
        if let Err(error) = outcome {
            tracing::debug!("a native the server ran was refused: {error}");
        }
        return;
    }
    let (error, results) = match outcome {
        Ok(results) => (None, results),
        Err(error) => (Some(error), Vec::new()),
    };
    if let Ok(mut answered) = ANSWERED.lock()
        && answered.len() < ANSWERS
    {
        answered.push_back(ToServer::NativeResult { id, error, results });
    }
}

/// From the session thread: the server asks for a native, for one of its resources.
pub fn request(id: u64, name: String, args: Vec<Value>, resource: Option<String>) {
    let Ok(mut queue) = QUEUE.lock() else { return };
    if queue.len() >= QUEUED {
        drop(queue);
        answer(id, Err("the game has too many natives to run".into()));
        return;
    }
    queue.push_back(Request {
        id,
        name,
        args,
        resource,
    });
}

/// For the session thread: what the natives run since the last call gave.
pub fn answers() -> Vec<ToServer> {
    ANSWERED
        .lock()
        .map(|mut answered| answered.drain(..).collect())
        .unwrap_or_default()
}

/// Put back answers that could not be sent yet, oldest first.
pub fn unsent(answers: Vec<ToServer>) {
    if let Ok(mut answered) = ANSWERED.lock() {
        for answer in answers.into_iter().rev() {
            answered.push_front(answer);
        }
    }
}

/// The session ended: what was asked of this game by that server is void.
pub fn clear() {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.clear();
    }
    if let Ok(mut answered) = ANSWERED.lock() {
        answered.clear();
    }
}

/// Find what a request names: everything that can be refused before the call is laid out.
pub(crate) fn find(request: &Request) -> Result<&'static romevi_natives::Native, String> {
    romevi_natives::table()
        .find(&request.name)
        .ok_or_else(|| "this game build has no such native".to_owned())
}

/// Run the queued natives. Once per frame, from the features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub unsafe fn tick(image: &Image) {
    let batch: Vec<Request> = match QUEUE.lock() {
        Ok(mut queue) => {
            let count = queue.len().min(PER_FRAME);
            queue.drain(..count).collect()
        }
        Err(_) => return,
    };
    // SAFETY: the caller's promise for the thread and scope.
    let ped = |player| unsafe { player_ped(image, player) };
    for request in batch {
        let resource = request.resource.as_deref().unwrap_or(SERVER);
        // A shared vehicle the call names is this game's copy of it; a player, their ped here.
        let mut args = request.args.clone();
        let found = find(&request);
        let outcome = romevi_session::native_args::resolve_handles(&mut args, shared_local, ped)
            .and_then(|()| found.clone())
            .and_then(|native| {
                // SAFETY: the caller's promise for the thread and scope.
                unsafe { execute(image, resource, native, &args) }
            });
        let call = match found {
            Ok(native) => described(native, &request.args),
            Err(_) => format!("{}(…)", request.name),
        };
        if let Some(line) = TRACE.note(Instant::now(), resource, request.id, &call, &outcome) {
            tracing::info!("{line}");
        }
        answer(request.id, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_go_back_only_when_the_server_wants_them() {
        clear();
        answer(0, Ok(vec![json!(1)]));
        answer(0, Err("refused".into()));
        assert!(answers().is_empty());
        answer(7, Ok(vec![json!(true)]));
        answer(8, Err("this game build has no such native".into()));
        let sent = answers();
        assert_eq!(
            sent,
            [
                ToServer::NativeResult {
                    id: 7,
                    error: None,
                    results: vec![json!(true)]
                },
                ToServer::NativeResult {
                    id: 8,
                    error: Some("this game build has no such native".into()),
                    results: vec![]
                },
            ]
        );
        // What could not be sent is kept in order for the next try.
        answer(9, Ok(vec![]));
        unsent(sent);
        let ids: Vec<u64> = answers()
            .into_iter()
            .map(|answer| match answer {
                ToServer::NativeResult { id, .. } => id,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(ids, [7, 8, 9]);
    }
}

//! Natives the server runs in this game.
//!
//! The server names a native by its hash with its arguments (`ToClient::Native`). The session
//! thread queues the call; the game's main thread runs the queue once per frame, inside the
//! framework's script scope, and what each native gave goes back with the next `PUSH`.
//!
//! Nothing the server sends is taken on trust: the native must be in this build's table
//! (`romevi_session::natives`), not refused there, its handler must identify itself in the
//! running game, and every argument must be of the kind its parameter takes. No argument is
//! ever an address: a pointer parameter gets a string or a buffer made here.

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_session::natives::{self, RESULT_CELLS};
use romevi_session::packet::ToServer;
use serde_json::Value;

/// Calls kept for the next frames; more are refused.
const QUEUED: usize = 2048;
/// Calls run in one frame.
const PER_FRAME: usize = 256;
/// Answers kept for the session thread.
const ANSWERS: usize = 4096;

struct Request {
    id: u64,
    name: String,
    args: Vec<Value>,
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

/// From the session thread: the server asks for a native.
pub fn request(id: u64, name: String, args: Vec<Value>) {
    let Ok(mut queue) = QUEUE.lock() else { return };
    if queue.len() >= QUEUED {
        drop(queue);
        answer(id, Err("the game has too many natives to run".into()));
        return;
    }
    queue.push_back(Request { id, name, args });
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

/// Lay a request out for its handler: everything that can be refused without the game.
fn prepare(request: &Request) -> Result<(&'static natives::Native, natives::Call), String> {
    let native = natives::table()
        .find(&request.name)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    Ok((native, natives::marshal(native, &request.args)?))
}

/// Run one native now, checked like the ones the server sends.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub(crate) unsafe fn run(image: &Image, name: &str, args: &[Value]) -> Result<Vec<Value>, String> {
    let native = natives::table()
        .find(name)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    // The framework's own calls are written as a script writes them: arguments left off
    // the end are zero.
    let call = natives::marshal(native, &natives::prepare(native, args)?)?;
    // SAFETY: the caller's promise for the thread and scope. The cells are laid out by
    // `marshal` for this native's parameters; its pointers point into `call`, which lives
    // until after the results are read.
    let cells: [u64; RESULT_CELLS] =
        unsafe { romevi_game::natives::invoke(image, native.hash, native.offset, &call.cells) }
            .map_err(|refused| faulted(native, refused))?;
    Ok(call.results(&cells))
}

/// Why the game did not run `native`, for the server; a fault is logged here too.
pub(crate) fn faulted(native: &natives::Native, refused: romevi_game::natives::Refused) -> String {
    if let romevi_game::natives::Refused::Faulted(fault) = refused {
        tracing::warn!(
            "native {} failed with {fault}; the game goes on",
            native.name
        );
    }
    format!("{}: {refused}", native.name)
}

/// Run the queued natives. Once per frame, from the features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub unsafe fn tick(image: &Image) {
    let batch: Vec<Request> = match QUEUE.lock() {
        Ok(mut queue) => {
            let count = queue.len().min(PER_FRAME);
            queue.drain(..count).collect()
        }
        Err(_) => return,
    };
    for request in batch {
        let outcome = prepare(&request).and_then(|(native, call)| {
            // SAFETY: the caller's promise for the thread and scope. The cells are laid out
            // by `marshal` for this native's parameters; its pointers point into `call`,
            // which lives until after the results are read.
            let cells: [u64; RESULT_CELLS] = unsafe {
                romevi_game::natives::invoke(image, native.hash, native.offset, &call.cells)
            }
            .map_err(|refused| faulted(native, refused))?;
            Ok(call.results(&cells))
        });
        answer(request.id, outcome);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_the_server_asks_is_checked_before_the_game_is_touched() {
        let request = |name: &str, args: Vec<Value>| Request {
            id: 1,
            name: name.into(),
            args,
        };
        // By hash, as the server sends it; by name too.
        let (native, call) = prepare(&request(
            "0xBA3B9AE430D463F9",
            vec![json!("000000000000000A000000000000000B"), json!(90.0)],
        ))
        .unwrap();
        assert_eq!(native.name, "SET_ENTITY_HEADING");
        assert_eq!(call.cells, [0xB, 0xA, u64::from(90.0f32.to_bits())]);
        assert!(
            prepare(&request(
                "SET_ENTITY_HEADING",
                vec![json!(null), json!(1.0)]
            ))
            .is_ok()
        );

        for (name, args, why) in [
            ("0x0000000000000001", vec![], "no such native"),
            ("0xBA3B9AE430D463F9", vec![json!(null)], "takes 2 arguments"),
            // An address where an entity belongs.
            (
                "0xBA3B9AE430D463F9",
                vec![json!(0x7FF6_1234_5678u64), json!(1.0)],
                "argument 1",
            ),
            ("VI_CRASH_NOW_INT", vec![json!(1)], "refused"),
            (
                "PRINTSTRING",
                vec![json!(0x7FF6_1234_5678u64)],
                "argument 1",
            ),
        ] {
            let error = prepare(&request(name, args)).err().expect(name);
            assert!(error.contains(why), "{name}: {error}");
        }
    }

    #[test]
    fn the_framework_s_own_natives_are_where_the_table_says() {
        // The 105 the framework calls by index were recovered from the previous client; the
        // table was built from other people's study of the same build. They agree.
        for (index, native) in romevi_game::natives::CATALOG.iter().enumerate() {
            let listed = natives::table()
                .by_hash(native.id)
                .unwrap_or_else(|| panic!("native {index} is not in the table"));
            assert_eq!(
                listed.offset, native.offset,
                "native {index} ({})",
                listed.name
            );
        }
    }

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
                ToServer::NuiCallback { id, .. } => id,
            })
            .collect();
        assert_eq!(ids, [7, 8, 9]);
    }
}

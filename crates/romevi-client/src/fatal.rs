//! Ending the game on purpose.
//!
//! The memory natives are called with is fixed and emptied after every call
//! (`romevi_session::natives::Scratch`), sized for the largest call the table allows, so it
//! does not run out. If it does anyway (a bug in ROME VI), or cannot be had at all, the game
//! does not go on dropping natives the server asked for: it says why in `framework.log`, tells
//! the server which resource and native it was running (if the connection allows), leaves the
//! server and gives the launcher its lease back, and closes.

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;

use crate::session::Status;

/// How long the session has to tell the server and leave before the game closes regardless.
const GOODBYE: Duration = Duration::from_secs(5);

/// The game's exit code when it ends itself (`EX_SOFTWARE`: an internal error).
pub const EXIT_CODE: i32 = 70;

/// Why the game is ending, and what was running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ending {
    pub reason: String,
    pub resource: String,
    pub native: String,
}

/// End the game: log, tell the server and leave it, then close the process. From the game's
/// main thread, which waits here (no more natives run) until the session is done or
/// [`GOODBYE`] has passed.
pub(crate) fn end(ending: Ending) -> ! {
    tracing::error!("ending the game: {}", ending.reason);
    if let Some(session) = crate::features::session() {
        session.end(ToServer::Ended {
            reason: ending.reason.clone(),
            resource: Some(ending.resource.clone()),
            native: Some(ending.native.clone()),
        });
        let deadline = Instant::now() + GOODBYE;
        while Instant::now() < deadline && !matches!(session.status(), Status::Offline(_)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    tracing::error!(
        "the game closes now (exit code {EXIT_CODE}): {}",
        ending.reason
    );
    std::process::exit(EXIT_CODE)
}

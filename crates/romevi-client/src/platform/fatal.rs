// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Ending the game on purpose.
//!
//! The memory natives are called with is fixed and emptied after every call
//! (`romevi_natives::Scratch`), sized for the largest call the table allows, so it
//! does not run out. If it does anyway (a bug in ROME VI), or cannot be had at all, the game
//! does not go on dropping natives the server asked for. Nor does it go on after a native
//! faulted (`crate::game::natives::native_fault`): the native may hold the game's native lock, and
//! the game would freeze. Either way it says why in `framework.log`, tells the server which
//! resource and native it was running (if the connection allows), leaves the server and gives
//! the launcher its lease back, tells the launcher why in words for the player, and closes. The
//! same when the framework's frame keeps failing (`attach::tick::stopped`).

use std::time::{Duration, Instant};

use romevi_session::packet::ToServer;

use crate::platform::session::Status;

/// How long the session has to tell the server and leave before the game closes regardless.
const GOODBYE: Duration = Duration::from_secs(5);
/// How often the goodbye's end is looked for.
const GOODBYE_POLL: Duration = Duration::from_millis(20);

/// The game's exit code when it ends itself (`EX_SOFTWARE`: an internal error).
pub const EXIT_CODE: i32 = 70;

/// Why the game is ending, and what was running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ending {
    /// For `framework.log` and the server: everything known.
    pub reason: String,
    /// For the player, shown by the launcher: short, and what to do.
    pub shown: String,
    /// Empty when no resource was running.
    pub resource: String,
    /// Empty when no native was running.
    pub native: String,
}

/// End the game: log, tell the server and leave it, then close the process. From the game's
/// main thread, which waits here (no more natives run) until the session is done or
/// [`GOODBYE`] has passed.
pub(crate) fn end(ending: Ending) -> ! {
    tracing::error!("ending the game: {}", ending.reason);
    crate::platform::recorder::write_now(crate::platform::recorder::Reason::SessionEnd);
    if let Some(session) = crate::platform::session::current() {
        session.end(ToServer::Ended {
            reason: ending.reason.clone(),
            resource: Some(ending.resource.clone()).filter(|name| !name.is_empty()),
            native: Some(ending.native.clone()).filter(|name| !name.is_empty()),
        });
        let deadline = Instant::now() + GOODBYE;
        while Instant::now() < deadline && !matches!(session.status(), Status::Offline(_)) {
            std::thread::sleep(GOODBYE_POLL);
        }
    }
    tracing::error!(
        "the game closes now (exit code {EXIT_CODE}): {}",
        ending.reason
    );
    tell_launcher(&ending.shown);
    std::process::exit(EXIT_CODE)
}

/// The game's last request: why it closes, for the launcher to show the player. An older
/// launcher does not know it; the game closes all the same.
fn tell_launcher(reason: &str) {
    if let Ok(link) = crate::platform::launcher::Link::of_game() {
        let reason = short(reason);
        // The game's last request: no number can come after it.
        if let Err(error) = link.request(
            u64::MAX,
            &crate::platform::launcher::Request::Offline { reason },
        ) {
            tracing::warn!("the launcher was not told why: {error:?}");
        }
    }
}

/// The game's exit code when it closes because it is not on the server (`EX_UNAVAILABLE`).
pub const OFFLINE_EXIT_CODE: i32 = 69;

/// The longest reason sent to the launcher, in characters: the request must fit the link's
/// 1024 bytes once encoded.
const REASON_CHARS: usize = 300;

/// `reason` as the launcher is told it.
pub(crate) fn short(reason: &str) -> String {
    reason.chars().take(REASON_CHARS).collect()
}

/// The game is not on the server (it could not join, or it lost the server or the launcher):
/// it does not go on as a single-player game. The reason goes to `framework.log` and to the
/// launcher, which shows it; then the game closes. From the game's main thread.
pub(crate) fn offline(reason: &str) -> ! {
    tracing::error!("not on the server, the game closes (exit code {OFFLINE_EXIT_CODE}): {reason}");
    crate::platform::recorder::write_now(crate::platform::recorder::Reason::SessionEnd);
    tell_launcher(reason);
    std::process::exit(OFFLINE_EXIT_CODE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_reason_fits_the_link() {
        use base64::Engine;
        let reason: String = "é".repeat(REASON_CHARS);
        let request = crate::platform::launcher::Request::Offline { reason };
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(serde_json::to_vec(&request).unwrap());
        assert!(payload.len() <= 1024, "{}", payload.len());
        assert!(
            serde_json::to_string(&request)
                .unwrap()
                .starts_with(r#"{"op":"offline","reason":"#)
        );
    }
}

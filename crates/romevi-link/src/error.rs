// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the end of a QUIC connection means for the session.

use romevi_quic::{Close, Reason};
use romevi_session::Error;
use std::io;

/// An I/O error of the QUIC transport, as the session reads it: one that ended the connection
/// with a known reason carries the session's kind for it (the server's close code: a kick, a
/// ban, the story, the launcher, too many connections; the server's key not being the pinned
/// one; no common protocol), which [`Error::from`] reads out. Anything else is left as it is.
pub fn transport(error: io::Error) -> io::Error {
    let known = Reason::of(&error).and_then(|reason| match reason {
        Reason::Identity => Some(Error::Identity),
        Reason::Version => Some(Error::Version),
        reason => match reason.close()? {
            Close::Kicked => Some(kicked(reason)),
            Close::Banned => Some(Error::Banned),
            Close::Story => Some(Error::Story),
            Close::Launcher => Some(Error::Launcher),
            Close::Full => Some(Error::Full),
            Close::Left | Close::Replaced | Close::Stopping => None,
        },
    });
    match known {
        Some(kind) => io::Error::other(kind),
        None => error,
    }
}

/// A kick, with the text the server's close reason carries after its word (`kicked <text>`).
fn kicked(reason: &Reason) -> Error {
    match reason {
        Reason::Closed { reason, .. } => {
            let text = reason.split_once(' ').map_or("", |(_, text)| text);
            match Error::from_answer(&format!("kicked {text}")) {
                Error::Kicked(text) => Error::Kicked(text),
                _ => Error::Kicked(None),
            }
        }
        _ => Error::Kicked(None),
    }
}

/// What the end of a QUIC connection, for `reason`, means for the session ([`transport`]).
pub fn closed(reason: Reason) -> Error {
    transport(io::Error::from(reason)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_connection_reads_as_what_closed_it() {
        let closed_with = |code: Close| {
            closed(Reason::Closed {
                code: code.code().into(),
                reason: String::new(),
            })
        };
        assert!(matches!(closed_with(Close::Kicked), Error::Kicked(None)));
        let with_text = closed(Reason::Closed {
            code: Close::Kicked.code().into(),
            reason: "kicked Spamming%20the chat".into(),
        });
        assert!(matches!(with_text, Error::Kicked(Some(text)) if text == "Spamming the chat"));
        assert!(matches!(closed_with(Close::Banned), Error::Banned));
        assert!(matches!(closed_with(Close::Story), Error::Story));
        assert!(matches!(closed_with(Close::Launcher), Error::Launcher));
        assert!(matches!(closed_with(Close::Full), Error::Full));
        assert!(matches!(closed(Reason::Refused), Error::Full));
        assert!(matches!(closed(Reason::Identity), Error::Identity));
        assert!(matches!(closed(Reason::Version), Error::Version));
        // Left, taken back elsewhere, the server stopping, silence: the connection was lost.
        for code in [Close::Left, Close::Replaced, Close::Stopping] {
            assert!(matches!(closed_with(code), Error::Io(_)), "{code:?}");
        }
        assert!(matches!(
            closed(Reason::TimedOut),
            Error::Io(error) if error.kind() == io::ErrorKind::TimedOut
        ));
        assert_eq!(Error::Identity.code(), "identity");
        assert!(matches!(Error::from_code("identity"), Error::Identity));
    }
}

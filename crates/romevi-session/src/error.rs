// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What can go wrong in a session, and its word on the wire.

use romevi_quic::{Close, Reason};
use std::io;

/// What can go wrong in a session. Each kind but [`Error::Io`] has a fixed message that players
/// and owners see (the owner's guides quote them), and a word on the wire ([`Error::code`]).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The transport failed; one that a server closed with a known code reads as that code's
    /// kind instead (see the `From<io::Error>` conversion).
    #[error(transparent)]
    Io(io::Error),
    #[error("invalid session message")]
    BadFrame,
    #[error("incompatible session protocol")]
    Version,
    #[error("invalid player name (1–20 letters, digits, hyphens or underscores)")]
    Name,
    #[error("invalid session key")]
    Key,
    #[error("Keep launcher open to play online.")]
    Launcher,
    #[error("You were removed from this server by an administrator.")]
    Kicked,
    #[error("This account is banned from this server.")]
    Banned,
    #[error("the server is full")]
    Full,
    #[error("the sign-in ticket is not valid or has expired")]
    Ticket,
    #[error("script event rate exceeded")]
    Rate,
    #[error("script resource is unavailable")]
    Resource,
    #[error("Your game did not leave the story for free roam. Restart it from the launcher.")]
    Story,
    #[error(
        "This server's identity does not match what the ROME VI portal lists. You were not \
         connected. Try again in a minute; if it stays, tell the server's owner."
    )]
    Identity,
}

/// An I/O error; one that ended a QUIC connection reads as what ended it: the server's close
/// code (a kick, a ban, the story, the launcher, too many connections), the server's key not
/// being the pinned one, or no common protocol. Anything else stays [`Error::Io`].
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        let known = Reason::of(&error).and_then(|reason| match reason {
            Reason::Identity => Some(Self::Identity),
            Reason::Version => Some(Self::Version),
            reason => match reason.close()? {
                Close::Kicked => Some(Self::Kicked),
                Close::Banned => Some(Self::Banned),
                Close::Story => Some(Self::Story),
                Close::Launcher => Some(Self::Launcher),
                Close::Full => Some(Self::Full),
                Close::Left | Close::Replaced | Close::Stopping => None,
            },
        });
        known.unwrap_or(Self::Io(error))
    }
}

impl From<Reason> for Error {
    fn from(reason: Reason) -> Self {
        io::Error::from(reason).into()
    }
}

impl Error {
    /// The word that follows `ERROR` on the wire for this kind. A transport failure has no word
    /// of its own and goes as `frame`.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Io(_) | Self::BadFrame => "frame",
            Self::Version => "version",
            Self::Name => "name",
            Self::Key => "key",
            Self::Launcher => "launcher",
            Self::Kicked => "kicked",
            Self::Banned => "banned",
            Self::Full => "full",
            Self::Ticket => "ticket",
            Self::Rate => "rate",
            Self::Resource => "resource",
            Self::Story => "story",
            Self::Identity => "identity",
        }
    }

    /// The kind an `ERROR` word names. A word this side does not know, in any case, reads as
    /// [`Error::BadFrame`].
    pub fn from_code(value: &str) -> Self {
        match value {
            "version" => Self::Version,
            "name" => Self::Name,
            "key" => Self::Key,
            "launcher" => Self::Launcher,
            "kicked" => Self::Kicked,
            "banned" => Self::Banned,
            "full" => Self::Full,
            "ticket" => Self::Ticket,
            "rate" => Self::Rate,
            "resource" => Self::Resource,
            "story" => Self::Story,
            "identity" => Self::Identity,
            _ => Self::BadFrame,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_connection_reads_as_what_closed_it() {
        let closed = |code: Close| {
            Error::from(Reason::Closed {
                code: code.code().into(),
                reason: String::new(),
            })
        };
        assert!(matches!(closed(Close::Kicked), Error::Kicked));
        assert!(matches!(closed(Close::Banned), Error::Banned));
        assert!(matches!(closed(Close::Story), Error::Story));
        assert!(matches!(closed(Close::Launcher), Error::Launcher));
        assert!(matches!(closed(Close::Full), Error::Full));
        assert!(matches!(Error::from(Reason::Refused), Error::Full));
        assert!(matches!(Error::from(Reason::Identity), Error::Identity));
        assert!(matches!(Error::from(Reason::Version), Error::Version));
        // Left, taken back elsewhere, the server stopping, silence: the connection was lost.
        for code in [Close::Left, Close::Replaced, Close::Stopping] {
            assert!(matches!(closed(code), Error::Io(_)), "{code:?}");
        }
        assert!(matches!(
            Error::from(Reason::TimedOut),
            Error::Io(error) if error.kind() == io::ErrorKind::TimedOut
        ));
        assert_eq!(Error::Identity.code(), "identity");
        assert!(matches!(Error::from_code("identity"), Error::Identity));
    }

    #[test]
    fn error_words_go_both_ways() {
        let kinds = [
            Error::Version,
            Error::Name,
            Error::Key,
            Error::Launcher,
            Error::Kicked,
            Error::Banned,
            Error::Full,
            Error::Ticket,
            Error::Rate,
            Error::Resource,
            Error::Story,
            Error::Identity,
        ];
        for kind in kinds {
            let back = Error::from_code(kind.code());
            assert_eq!(
                std::mem::discriminant(&back),
                std::mem::discriminant(&kind),
                "{}",
                kind.code()
            );
        }
        for word in [
            "frame",
            "bad-frame",
            "accounts-off",
            "host-present",
            "",
            "FULL",
        ] {
            assert!(matches!(Error::from_code(word), Error::BadFrame), "{word}");
        }
        assert_eq!(Error::BadFrame.code(), "frame");
        assert_eq!(Error::Io(io::ErrorKind::Other.into()).code(), "frame");
    }
}

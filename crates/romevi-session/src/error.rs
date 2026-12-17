// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What can go wrong in a session, and its word on the wire.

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

/// An I/O error. One a transport raised as a session error (`romevi_link::error::transport` puts it there) reads
/// as that error; anything else stays [`Error::Io`].
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.downcast::<Self>() {
            Ok(known) => known,
            Err(error) => Self::Io(error),
        }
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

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
    /// Removed by a moderator or a resource, with the reason shown to the player when one was
    /// given (`ERROR kicked <text>`; the connection's close reason `kicked <text>`).
    #[error("{}", kicked(.0.as_deref()))]
    Kicked(Option<String>),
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
    /// A resource did not let the player in while they connected (`ERROR refused <text>`): its
    /// text, or none for the general one.
    #[error("{}", refused(.0))]
    Refused(String),
}

/// What a player removed with `text` (or without) is shown.
fn kicked(text: Option<&str>) -> String {
    match text {
        Some(text) if !text.is_empty() => format!("You were removed from this server: {text}"),
        _ => "You were removed from this server by an administrator.".to_owned(),
    }
}

/// What a player a resource did not let in is shown: its text, or the general one.
fn refused(text: &str) -> String {
    if text.is_empty() {
        "This server did not let you in.".to_owned()
    } else {
        text.to_owned()
    }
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
            Self::Kicked(_) => "kicked",
            Self::Banned => "banned",
            Self::Full => "full",
            Self::Ticket => "ticket",
            Self::Rate => "rate",
            Self::Resource => "resource",
            Self::Story => "story",
            Self::Identity => "identity",
            Self::Refused(_) => "refused",
        }
    }

    /// The text a kind carries for the player (a kick's reason, a refusal's words), if any.
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Kicked(Some(text)) | Self::Refused(text) if !text.is_empty() => Some(text),
            _ => None,
        }
    }

    /// What follows `ERROR` on the wire: the word, then the text (escaped, `crate::text`) when
    /// the kind carries one.
    pub fn answer(&self) -> String {
        match self.text() {
            Some(text) => format!("{} {}", self.code(), crate::text::escape(text)),
            None => self.code().to_owned(),
        }
    }

    /// The kind what follows `ERROR` names ([`Error::answer`]), with its text: a kick's or a
    /// refusal's text is cleaned of control characters and cut to [`crate::text::MAX_TEXT`].
    pub fn from_answer(answer: &str) -> Self {
        let (word, rest) = answer.split_once(' ').unwrap_or((answer, ""));
        let text = crate::text::unescape(rest)
            .map(|text| crate::text::shown(&text, crate::text::MAX_TEXT))
            .unwrap_or_default();
        match Self::from_code(word) {
            Self::Kicked(_) => Self::Kicked(Some(text).filter(|text| !text.is_empty())),
            Self::Refused(_) => Self::Refused(text),
            kind => kind,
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
            "kicked" => Self::Kicked(None),
            "banned" => Self::Banned,
            "full" => Self::Full,
            "ticket" => Self::Ticket,
            "rate" => Self::Rate,
            "resource" => Self::Resource,
            "story" => Self::Story,
            "identity" => Self::Identity,
            "refused" => Self::Refused(String::new()),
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
            Error::Kicked(None),
            Error::Banned,
            Error::Full,
            Error::Ticket,
            Error::Rate,
            Error::Resource,
            Error::Story,
            Error::Identity,
            Error::Refused(String::new()),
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

    #[test]
    fn a_kick_and_a_refusal_carry_their_text_both_ways() {
        let kick = Error::Kicked(Some("Spamming the chat: 5 min".into()));
        assert_eq!(kick.answer(), "kicked Spamming the chat: 5 min");
        assert_eq!(
            kick.to_string(),
            "You were removed from this server: Spamming the chat: 5 min"
        );
        let back = Error::from_answer(&kick.answer());
        assert!(matches!(&back, Error::Kicked(Some(text)) if text == "Spamming the chat: 5 min"));
        // Without a reason: the word alone, and the general message.
        assert_eq!(Error::Kicked(None).answer(), "kicked");
        assert!(matches!(Error::from_answer("kicked"), Error::Kicked(None)));
        assert_eq!(
            Error::Kicked(None).to_string(),
            "You were removed from this server by an administrator."
        );
        let banned = Error::Refused("Banned: cheating \u{2014} appeal on the forum".into());
        let line = banned.answer();
        assert!(line.is_ascii(), "{line}");
        assert!(
            matches!(Error::from_answer(&line), Error::Refused(text) if text == "Banned: cheating \u{2014} appeal on the forum")
        );
        assert_eq!(Error::Refused(String::new()).answer(), "refused");
        assert_eq!(
            Error::from_answer("refused").to_string(),
            "This server did not let you in."
        );
        // Control characters a peer sent are shown as spaces; other kinds ignore a text.
        assert!(
            matches!(Error::from_answer("refused a%0Ab"), Error::Refused(text) if text == "a b")
        );
        assert!(matches!(Error::from_answer("full anything"), Error::Full));
    }
}

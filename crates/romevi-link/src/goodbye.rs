// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's goodbye: why it leaves, said in the reason text of the QUIC close that ends its
//! connection ([`Close::Left`]). A connection that is only lost, or dropped to make another, says
//! nothing.

use romevi_quic::{Close, Reason};

use crate::Connection;

/// Why a game leaves its server for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goodbye {
    /// The player left the server.
    Left,
    /// The player goes on to another server.
    OtherServer,
    /// The launcher beside the game is gone, and online play needs it.
    LauncherGone,
    /// The game cannot go on and closes itself.
    Failed,
}

impl Goodbye {
    const ALL: [Self; 4] = [
        Self::Left,
        Self::OtherServer,
        Self::LauncherGone,
        Self::Failed,
    ];

    /// The word on the wire.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::OtherServer => "other-server",
            Self::LauncherGone => "launcher-gone",
            Self::Failed => "failed",
        }
    }

    /// The goodbye the peer's end of a connection says; none when it says none.
    pub fn of(end: &Reason) -> Option<Self> {
        match end {
            Reason::Closed { code, reason } if Close::from_code(*code) == Some(Close::Left) => {
                Self::ALL.into_iter().find(|bye| bye.word() == reason)
            }
            _ => None,
        }
    }
}

impl Connection {
    /// Leave the server for good: its seat is free as soon as the server hears it. Nothing is said
    /// on a connection that ended already.
    pub fn say_goodbye(&self, goodbye: Goodbye) {
        self.quic.close(Close::Left.code(), goodbye.word());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closed(code: Close, reason: &str) -> Reason {
        Reason::Closed {
            code: code.code().into(),
            reason: reason.into(),
        }
    }

    #[test]
    fn only_the_peers_own_words_are_a_goodbye() {
        for bye in Goodbye::ALL {
            assert_eq!(Goodbye::of(&closed(Close::Left, bye.word())), Some(bye));
        }
        // A connection dropped without a word, a word nobody knows, another code, a lost one.
        assert_eq!(Goodbye::of(&closed(Close::Left, "")), None);
        assert_eq!(Goodbye::of(&closed(Close::Left, "later")), None);
        assert_eq!(Goodbye::of(&closed(Close::Kicked, "left")), None);
        assert_eq!(Goodbye::of(&Reason::TimedOut), None);
        let ours = Reason::Local {
            code: Close::Left.code().into(),
            reason: "left".into(),
        };
        assert_eq!(Goodbye::of(&ours), None);
    }
}

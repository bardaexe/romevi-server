// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Signing in to the server's console from the game with the server's RCON password (protocol 42,
//! since its second release). The player asks for it in the chat (`/rcon`), the server has the
//! player's game open a field of the framework's own ([`crate::packet::ToClient::ConsoleAsk`]), and
//! what is typed there goes to the server's own code alone
//! ([`crate::packet::ToServer::ConsoleSignIn`]): no page or script of a resource sees it.
//!
//! A server that knows this names [`ANNOUNCED`] among the features' systems, which older games keep
//! and never read; only a game that answered (`console.support`) is asked.
use serde::{Deserialize, Serialize};

/// The name among the features' systems that says the server knows this.
pub const ANNOUNCED: &str = "console_sign_in";
/// The most bytes of a password a game sends, and a server reads.
pub const MAX_PASSWORD: usize = 128;
/// How long a field stands open before its answer counts no more, in seconds.
pub const ASK_SECONDS: u64 = 120;

/// What was typed into the field. It is written nowhere but on the wire: `{:?}` shows none of it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Typed(String);

impl Typed {
    /// `text` as it was typed.
    pub fn new(text: String) -> Self {
        Self(text)
    }

    /// The text itself: to compare it with the password, and for nothing else.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Typed(..)")
    }
}

/// How a sign-in ended: the field closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignIn {
    /// The player is the server's console from now on, until they leave.
    Done,
    /// Too many wrong passwords: not before some time has passed.
    Locked,
    /// The field stood open for too long, or it is not the one the server opened last.
    Late,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::{ToClient, ToServer};

    #[test]
    fn what_was_typed_is_never_written_out() {
        let packet = ToServer::ConsoleSignIn {
            ask: "a1".into(),
            password: Typed::new("correct horse battery".into()),
        };
        let shown = format!("{packet:?}");
        assert!(!shown.contains("horse"), "{shown}");
        let sent = ToServer::decode(&packet.encode().unwrap()).unwrap();
        assert_eq!(sent, packet);
    }

    #[test]
    fn the_server_s_words_round_trip() {
        for packet in [
            ToClient::ConsoleAsk {
                ask: "a1".into(),
                left: None,
            },
            ToClient::ConsoleAsk {
                ask: "a2".into(),
                left: Some(3),
            },
            ToClient::ConsoleTold {
                result: SignIn::Locked,
                seconds: 900,
            },
        ] {
            assert_eq!(ToClient::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
    }
}

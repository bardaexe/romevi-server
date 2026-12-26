// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game started to join a server in which ROME VI certainly does not run: the launcher tells the player
//! why, and the game closes instead of going on into the story. A game started without a server goes on.

use crate::platform::{fatal, settings};

/// What kept ROME VI out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// It could not start in this game.
    NotStarted,
    /// The game would have written to the player's own saves.
    OwnSaves,
    /// Something else wrote over the place it starts from.
    InTheWay,
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Why::NotStarted => {
                "ROME VI could not start in the game, so you did not join the server. The game \
                 closed. Try to join again."
            }
            Why::OwnSaves => {
                "This start could have changed your own saves, so you did not join the server. The \
                 game closed. Join again from the ROME VI launcher."
            }
            Why::InTheWay => {
                "Another mod kept ROME VI from starting, so you did not join the server. The game \
                 closed. Take other mods out, then join again."
            }
        }
    }
}

/// Close the game when it was started to join a server; otherwise nothing.
pub(super) fn close_instead(why: Why) {
    if is_a_server(settings::server().as_deref()) {
        fatal::offline(why.words());
    }
}

fn is_a_server(named: Option<&str>) -> bool {
    named.is_some_and(|server| !server.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_of_the_story_is_never_closed() {
        assert!(is_a_server(Some("203.0.113.5:30120")));
        for story in [None, Some(""), Some(" ")] {
            assert!(!is_a_server(story));
        }
    }
}

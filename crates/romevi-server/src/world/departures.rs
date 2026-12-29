// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a player's seat came to its end: what the console says of it, and the reason resources hear
//! (`Player.OnLeft`). What a game or its launcher says of itself is information, never proof: it
//! frees that player's own seat and nothing else.
use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use crate::world::World;

/// The most departures kept for the resources to hear; on a server without any the oldest go.
const MAX_KEPT: usize = 4096;
/// From here on a process's exit code is an error of the system (an access violation, say), known
/// by its hexadecimal number.
const SYSTEM_ERROR: u32 = 0xC000_0000;
const SECONDS_PER_MINUTE: u64 = 60;

/// Where a player who left on purpose went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// Off the server; nobody said where to.
    Out,
    /// They quit the game, or closed its window.
    Quit,
    OtherServer,
    SinglePlayer,
    /// They closed the launcher, which online play needs.
    Launcher,
}

/// Why a seat is free again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Departure {
    Left(Way),
    /// The game's process ended by itself, with this exit code when it is known.
    Crashed(Option<i64>),
    /// The game said it cannot go on, and closed itself.
    Failed,
    /// The launcher gave its lease back without a word (it was closed, not the game).
    Unsaid,
}

impl Departure {
    /// The reason a script reads.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Left(_) => "left",
            Self::Crashed(_) | Self::Failed => "crashed",
            Self::Unsaid => "disconnected",
        }
    }

    /// The console's words for `who`.
    pub(crate) fn told(self, who: &str) -> String {
        match self {
            Self::Left(Way::Out) => format!("{who} left the server"),
            Self::Left(Way::Quit) => format!("{who} left: they quit the game"),
            Self::Left(Way::OtherServer) => format!("{who} left for another server"),
            Self::Left(Way::SinglePlayer) => format!("{who} left for single player"),
            Self::Left(Way::Launcher) | Self::Unsaid => {
                format!("{who} left: their launcher closed")
            }
            Self::Crashed(Some(code)) => format!("{who}'s game crashed (exit code {})", Code(code)),
            Self::Crashed(None) => format!("{who}'s game crashed"),
            Self::Failed => format!("{who}'s game could not go on and closed"),
        }
    }
}

/// A process's exit code as people look it up.
struct Code(i64);

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Windows' codes are 32 bits; the launcher may read them signed.
        let bits = self.0 as u32;
        if bits >= SYSTEM_ERROR {
            write!(f, "0x{bits:08X}")
        } else {
            write!(f, "{}", self.0)
        }
    }
}

/// How long a step took, for the console: `42 s`, `1 min 12 s`.
pub(crate) struct Took(pub(crate) Duration);

impl fmt::Display for Took {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0.as_secs();
        match (seconds / SECONDS_PER_MINUTE, seconds % SECONDS_PER_MINUTE) {
            (0, seconds) => write!(f, "{seconds} s"),
            (minutes, seconds) => write!(f, "{minutes} min {seconds} s"),
        }
    }
}

/// The departures of the players whose seats are free.
#[derive(Default)]
pub(crate) struct Departures {
    /// Until the resources hear them.
    pub(crate) unheard: BTreeMap<PlayerId, Departure>,
    /// How many since the server started, by how.
    pub(crate) counted: Gone,
}

/// How many players left since the server started, by how.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Gone {
    /// On purpose.
    pub(crate) left: u64,
    /// Their game ended by an error.
    pub(crate) crashed: u64,
    /// Their launcher closed.
    pub(crate) disconnected: u64,
    /// Nobody said: the connection was lost, or a moderator removed them.
    pub(crate) lost: u64,
}

impl Gone {
    /// One more, with `departure` or with none said.
    pub(crate) fn count(&mut self, departure: Option<Departure>) {
        match departure {
            Some(Departure::Left(Way::Launcher) | Departure::Unsaid) => self.disconnected += 1,
            Some(Departure::Left(_)) => self.left += 1,
            Some(Departure::Crashed(_) | Departure::Failed) => self.crashed += 1,
            None => self.lost += 1,
        }
    }

    /// Those of `self` that were not in `before`.
    pub(crate) fn since(self, before: Self) -> Self {
        Self {
            left: self.left.saturating_sub(before.left),
            crashed: self.crashed.saturating_sub(before.crashed),
            disconnected: self.disconnected.saturating_sub(before.disconnected),
            lost: self.lost.saturating_sub(before.lost),
        }
    }

    pub(crate) fn and(self, more: Self) -> Self {
        Self {
            left: self.left + more.left,
            crashed: self.crashed + more.crashed,
            disconnected: self.disconnected + more.disconnected,
            lost: self.lost + more.lost,
        }
    }
}

impl<L> World<L> {
    /// `name (player 4)`, for the log.
    pub(crate) fn who(&self, id: PlayerId) -> String {
        format!("{} (player {})", self.name(id), id.get())
    }

    /// `id`'s seat ends with `departure` at `now`: said on the console, kept for the resources, and
    /// the seat is free.
    pub(crate) fn depart(&mut self, id: PlayerId, departure: Departure, now: Instant) {
        let told = departure.told(&self.who(id));
        match self.seats.get(&id).and_then(|seat| seat.loading(now)) {
            Some(loading) => {
                info!(
                    "player",
                    "{told} while still loading, after {}",
                    Took(loading)
                );
            }
            None => info!("player", "{told}"),
        }
        self.departures.unheard.insert(id, departure);
        while self.departures.unheard.len() > MAX_KEPT {
            self.departures.unheard.pop_first();
        }
        self.remove(id);
    }

    /// Why `id` is gone, once, when it is known.
    pub(crate) fn take_departure(&mut self, id: PlayerId) -> Option<Departure> {
        self.departures.unheard.remove(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_departure_has_its_words_and_its_reason() {
        let left = Departure::Left;
        let cases = [
            (left(Way::Out), "ada left the server", "left"),
            (left(Way::Quit), "ada left: they quit the game", "left"),
            (
                left(Way::OtherServer),
                "ada left for another server",
                "left",
            ),
            (
                left(Way::SinglePlayer),
                "ada left for single player",
                "left",
            ),
            (
                left(Way::Launcher),
                "ada left: their launcher closed",
                "left",
            ),
            (
                Departure::Unsaid,
                "ada left: their launcher closed",
                "disconnected",
            ),
            (Departure::Crashed(None), "ada's game crashed", "crashed"),
            (
                Departure::Crashed(Some(1)),
                "ada's game crashed (exit code 1)",
                "crashed",
            ),
            (
                Departure::Crashed(Some(-1_073_741_819)),
                "ada's game crashed (exit code 0xC0000005)",
                "crashed",
            ),
            (
                Departure::Failed,
                "ada's game could not go on and closed",
                "crashed",
            ),
        ];
        for (departure, told, word) in cases {
            assert_eq!(departure.told("ada"), told);
            assert_eq!(departure.word(), word);
        }
    }

    #[test]
    fn a_step_says_how_long_it_took() {
        assert_eq!(Took(Duration::from_millis(900)).to_string(), "0 s");
        assert_eq!(Took(Duration::from_secs(42)).to_string(), "42 s");
        assert_eq!(Took(Duration::from_secs(132)).to_string(), "2 min 12 s");
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game models' screens players use (`dui:SetOnModelScreen` with `use`): what each game
//! reports (`screen.used`), checked, as resources hear it (`Player.OnModelScreenOpened`,
//! `Player.OnModelScreenClosed`, `player:GetModelScreen`). While a player's screen is open, a
//! transfer their game makes by itself is refused without asking the resources: the game's own
//! menu under the page is not what the player sees. Plain state: the time is an argument.
//!
//! What a game says is a claim. An open screen takes something from its player (their own
//! transfers) and gives them nothing the server does not decide itself. It lasts only while the
//! game goes on saying so ([`SCREEN_UNHEARD`]) and the player, as the server has them, lives and
//! stands near it ([`SCREEN_LEFT_RANGE`]): a close that never came locks nobody out, and an opening
//! kept up from elsewhere is over.

mod rules;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How far from where the server has the player a screen they open may be, in metres.
pub(crate) const SCREEN_CLAIM_RANGE: f32 = 10.0;
/// How far from the screen the server may have the player before it counts as left, in metres:
/// more than [`SCREEN_CLAIM_RANGE`], so one at its edge does not open and close in turns.
pub(crate) const SCREEN_LEFT_RANGE: f32 = 15.0;
/// How long a screen stays open without its game saying that it still is. A game says so every
/// five seconds, so two of its words may be lost.
pub(crate) const SCREEN_UNHEARD: Duration = Duration::from_secs(15);
/// How far apart two places of the same screen may be said, in metres.
const SAME_PLACE: f32 = 1.0;

/// A screen a player uses: the resource whose page is on it, the prop's model and place.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    pub(crate) resource: String,
    pub(crate) model: u64,
    pub(crate) position: [f32; 3],
}

impl Screen {
    /// As resources see it: `{ resource, model, position }`, the model as `0x` and 16 hex digits.
    pub(crate) fn value(&self) -> Value {
        json!({
            "resource": self.resource,
            "model": format!("0x{:016x}", self.model),
            "position": self.position,
        })
    }
}

/// What a game said: its player opened a screen or still has it open (`on`), or closed it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Used {
    pub(crate) screen: Screen,
    pub(crate) on: bool,
}

/// What the server knows to check a report by: whether the resource runs and has pages in the
/// world, and how it has the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Facts {
    pub(crate) has_pages: bool,
    pub(crate) player: Stand,
}

/// Where the server has a player, none before their first pose, and whether they are dead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Stand {
    pub(crate) at: Option<[f32; 3]>,
    pub(crate) dead: bool,
}

/// What resources are to hear.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fired {
    Opened { player: u64, screen: Screen },
    Closed { player: u64, screen: Screen },
}

impl Fired {
    /// The hook's id and its arguments.
    pub(crate) fn hook(&self) -> (&'static str, Vec<Value>) {
        match self {
            Fired::Opened { player, screen } => (
                "Player.OnModelScreenOpened",
                vec![json!(player), screen.value()],
            ),
            Fired::Closed { player, screen } => (
                "Player.OnModelScreenClosed",
                vec![json!(player), screen.value()],
            ),
        }
    }
}

/// One open screen, and when its game last said that it is.
#[derive(Clone, Debug, PartialEq)]
struct Open {
    screen: Screen,
    heard: Instant,
}

/// The screens players have open.
#[derive(Debug, Default)]
pub(crate) struct Screens {
    open: BTreeMap<u64, Open>,
    /// The players whose refused transfer was logged this visit.
    noted: BTreeSet<u64>,
    fired: Vec<Fired>,
}

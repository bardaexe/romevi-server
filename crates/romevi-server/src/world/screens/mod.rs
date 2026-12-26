// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game models' screens players use (`dui:SetOnModelScreen` with `use`): what each game
//! reports (`screen.used`), checked, as resources hear it (`Player.OnModelScreenOpened`,
//! `Player.OnModelScreenClosed`, `player:GetModelScreen`). While a player's screen is open, a
//! transfer their game makes by itself is refused without asking the resources: the game's own
//! menu under the page is not what the player sees. Plain state: the time is an argument.

mod rules;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How far from where the server has the player a screen they open may be, in metres.
pub(crate) const SCREEN_CLAIM_RANGE: f32 = 10.0;
/// How long a screen stays open without its game saying it closed: a visit is minutes at most.
pub(crate) const SCREEN_USE_LONGEST: Duration = Duration::from_secs(10 * 60);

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

/// What a game said: its player opened (`on`) or closed a screen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Used {
    pub(crate) screen: Screen,
    pub(crate) on: bool,
}

/// What the server knows to check a report by: whether the resource runs and has pages in the
/// world, and where it has the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Facts {
    pub(crate) has_pages: bool,
    pub(crate) at: Option<[f32; 3]>,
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

/// One open screen, and since when.
#[derive(Clone, Debug, PartialEq)]
struct Open {
    screen: Screen,
    since: Instant,
}

/// The screens players have open.
#[derive(Debug, Default)]
pub(crate) struct Screens {
    open: BTreeMap<u64, Open>,
    /// The players whose refused transfer was logged this visit.
    noted: BTreeSet<u64>,
    fired: Vec<Fired>,
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Bringing a look's styles into the kit store before its pieces go on: the rules of ExtendedShops'
//! NPC outfits (`src/styles/npc_outfits.cpp`), for people instead of shop tiles. A piece whose kit
//! is not in the store and that a street person's outfit brings has that outfit asked for (a few
//! a quarter second apart, each model at most five times, 30 seconds apart); the look goes on once
//! every such kit is there, or after ten seconds with what is. An outfit is held while someone's
//! look needs it, given back 90 seconds after nobody's does, and at most 60 are held that nobody
//! needs. The game is reached through [`Kits`], so every rule is tested without it.

use std::collections::{BTreeMap, BTreeSet};

use romevi_game::every_style::{Request, model_of_kit};
use romevi_game::outfit::{Guid, Source};

/// The game, as bringing styles in uses it.
pub(crate) trait Kits {
    /// Whether `kit` is in the kit store now; `None` when the game cannot be asked.
    fn in_store(&mut self, kit: u32) -> Option<bool>;
    /// Asks for `model`'s first outfit: the request the game took.
    fn request(&mut self, model: u64) -> Option<Request>;
    /// Gives a request back.
    fn release(&mut self, request: Request);
    fn live(&mut self, ped: Guid) -> bool;
}

/// Frames between two looks at what is in the store (a quarter second at 60 frames a second).
pub(crate) const CHECK_EVERY: u64 = 15;
/// Outfits asked for in one look.
const MOST_ASKS_PER_CHECK: usize = 3;
/// How often one model's outfit is asked for, and the frames between two asks (30 seconds).
const MOST_ASKS: u32 = 5;
const ASK_AGAIN: u64 = 1800;
/// Frames a look waits for its styles before it goes on with what is there (ten seconds).
pub(crate) const WAIT_MOST: u64 = 600;
/// Frames an outfit nobody's look needs is kept (90 seconds), and how many such are kept.
const KEEP_IDLE: u64 = 5400;
const MOST_IDLE: usize = 60;
/// Frames between two looks at who is still there (five seconds).
const PEOPLE_EVERY: u64 = 300;

/// A look waiting for its styles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ready {
    pub(crate) ped: Guid,
    pub(crate) model: u64,
    pub(crate) pieces: Vec<u32>,
    pub(crate) source: Source,
}

#[derive(Clone, Debug)]
struct Waiting {
    look: Ready,
    since: u64,
    looked: bool,
}

/// A street person's outfit asked for.
#[derive(Clone, Debug, Default)]
struct Held {
    request: Option<Request>,
    asks: u32,
    last_ask: u64,
    idle_since: Option<u64>,
}

/// The looks waiting for their styles, the outfits asked for, and whose looks need which.
#[derive(Debug, Default)]
pub(crate) struct Bringer {
    frame: u64,
    waiting: BTreeMap<Guid, Waiting>,
    held: BTreeMap<u64, Held>,
    needs: BTreeMap<Guid, BTreeSet<u64>>,
    give_back: Vec<Request>,
}

/// The models whose outfits bring `pieces`' styles.
fn models_of(pieces: &[u32]) -> BTreeSet<u64> {
    pieces
        .iter()
        .filter_map(|&piece| model_of_kit(piece))
        .collect()
}

impl Bringer {
    /// `ped` (of `model`) is to wear `pieces`, once their styles are in: replaces what it waited for.
    pub(crate) fn dress(&mut self, ped: Guid, model: u64, pieces: &[u32], source: Source) {
        self.needs.insert(ped, models_of(pieces));
        let look = Ready {
            ped,
            model,
            pieces: pieces.to_vec(),
            source,
        };
        let since = self.frame;
        self.waiting.insert(
            ped,
            Waiting {
                look,
                since,
                looked: false,
            },
        );
    }

    /// `ped` wears nothing of ours any more.
    pub(crate) fn forget(&mut self, ped: Guid) {
        self.waiting.remove(&ped);
        self.needs.remove(&ped);
    }

    pub(crate) fn waiting(&self, ped: Guid) -> bool {
        self.waiting.contains_key(&ped)
    }

    /// Everything dropped; the outfits are given back at the next step.
    pub(crate) fn clear(&mut self) {
        self.waiting.clear();
        self.needs.clear();
        let held = std::mem::take(&mut self.held);
        self.give_back
            .extend(held.into_values().filter_map(|held| held.request));
    }

    /// One frame: requests given back, outfits asked for, and the looks whose styles are in.
    pub(crate) fn step(&mut self, kits: &mut impl Kits) -> Vec<Ready> {
        self.frame = self.frame.saturating_add(1);
        for request in self.give_back.drain(..) {
            kits.release(request);
        }
        let check = self.frame.is_multiple_of(CHECK_EVERY);
        let peds: Vec<Guid> = self
            .waiting
            .iter()
            .filter(|(_, waiting)| check || !waiting.looked)
            .map(|(ped, _)| *ped)
            .collect();
        let mut asks = 0;
        let mut ready = Vec::new();
        for ped in peds {
            if let Some(look) = self.look_at(kits, ped, &mut asks) {
                ready.push(look);
            }
        }
        if self.frame.is_multiple_of(PEOPLE_EVERY) {
            self.tidy(kits);
        }
        ready
    }

    /// Whether `ped`'s styles are in (or it waited long enough): its look, then.
    fn look_at(&mut self, kits: &mut impl Kits, ped: Guid, asks: &mut usize) -> Option<Ready> {
        let waiting = self.waiting.get_mut(&ped)?;
        waiting.looked = true;
        let mut missing = BTreeSet::new();
        for &piece in &waiting.look.pieces {
            if let Some(model) = model_of_kit(piece)
                && kits.in_store(piece) == Some(false)
            {
                missing.insert(model);
            }
        }
        let waited = self.frame.saturating_sub(waiting.since);
        if missing.is_empty() || waited >= WAIT_MOST {
            if !missing.is_empty() {
                tracing::info!(
                    "look: {ped:032X}: {} street people's outfits did not bring their styles in time; \
                     dressed with what is there",
                    missing.len()
                );
            }
            return self.waiting.remove(&ped).map(|waiting| waiting.look);
        }
        for model in missing {
            if *asks >= MOST_ASKS_PER_CHECK {
                break;
            }
            if self.ask(kits, model) {
                *asks += 1;
            }
        }
        None
    }

    /// Asks for `model`'s outfit unless it is asked for already or asked too often: whether it was.
    fn ask(&mut self, kits: &mut impl Kits, model: u64) -> bool {
        let frame = self.frame;
        let held = self.held.entry(model).or_default();
        let again = held.asks == 0 || frame.saturating_sub(held.last_ask) >= ASK_AGAIN;
        if held.request.is_some() || held.asks >= MOST_ASKS || !again {
            return false;
        }
        held.asks += 1;
        held.last_ask = frame;
        held.request = kits.request(model);
        tracing::info!(
            "look: street person {model:016X}'s outfit asked for, to bring their styles in ({})",
            if held.request.is_some() {
                "taken"
            } else {
                "not taken yet"
            }
        );
        true
    }

    /// Who is gone lets go; outfits nobody needs are given back once idle long enough or too many.
    fn tidy(&mut self, kits: &mut impl Kits) {
        self.needs.retain(|&ped, _| kits.live(ped));
        let mut needed: BTreeSet<u64> = self.needs.values().flatten().copied().collect();
        for waiting in self.waiting.values() {
            needed.extend(models_of(&waiting.look.pieces));
        }
        let frame = self.frame;
        let mut idle = Vec::new();
        for (&model, held) in &mut self.held {
            if needed.contains(&model) {
                held.idle_since = None;
            } else {
                let since = *held.idle_since.get_or_insert(frame);
                idle.push((since, model));
            }
        }
        idle.sort_unstable();
        let over = idle.len().saturating_sub(MOST_IDLE);
        for (index, (since, model)) in idle.into_iter().enumerate() {
            if (index < over || frame.saturating_sub(since) >= KEEP_IDLE)
                && let Some(request) = self.held.remove(&model).and_then(|held| held.request)
            {
                kits.release(request);
            }
        }
    }

    /// The outfits held now.
    #[cfg(test)]
    pub(crate) fn held(&self) -> usize {
        self.held
            .values()
            .filter(|held| held.request.is_some())
            .count()
    }
}

#[cfg(test)]
#[path = "bring_tests.rs"]
mod tests;

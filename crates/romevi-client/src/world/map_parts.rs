// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map parts of the game's own world that resources show or hide (`Order::MapPart`): kept,
//! and put right in this game a few a frame.
//!
//! Before the server first changes a part, the game is asked whether it shows it
//! (`IS_IPL_ACTIVE_HASH`): that is what the part goes back to when the server gives it back. A
//! part the game could not say is left as it is then. Each round every kept part is compared
//! with the game's and requested (`REQUEST_IPL_HASH`) or removed (`REMOVE_IPL_HASH`) again while
//! it differs, so a change the game did not take is tried again. A part given back is forgotten
//! once the game shows it as it was, or after [`GIVE_BACK_ROUNDS`] rounds that did not. The
//! session ending gives every part back.
//!
//! That the game reports a part as shown at once after a request is not checked in the game: a
//! part it reports later is only requested once more each round.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::Order;
use serde_json::json;

use crate::game::{Game, native};

/// The most parts looked at in one frame: a round of the most parts takes 128 frames.
const PARTS_A_FRAME: usize = 8;
/// The most parts kept, as the server keeps them.
const MAX_PARTS: usize = 1024;
/// Rounds a part given back is put right before it is left as the game has it.
const GIVE_BACK_ROUNDS: u32 = 20;

/// What this game knows of the parts: whether one shows, and showing or hiding it.
pub(super) trait Parts {
    /// Whether the game shows `part`; none when it could not say.
    fn shown(&self, part: u64) -> Option<bool>;
    /// Show or hide `part`.
    fn set(&self, part: u64, shown: bool);
}

/// A kept part.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    /// What the server wants; none: given back.
    wanted: Option<bool>,
    /// Whether the game showed it before the server changed it: none until asked; `Some(None)`
    /// when the game could not say.
    before: Option<Option<bool>>,
    /// Rounds spent giving it back.
    rounds: u32,
}

/// The kept parts, and the part the next frame starts at.
#[derive(Debug, Default)]
pub(super) struct Kept {
    parts: BTreeMap<u64, Part>,
    next: u64,
}

impl Kept {
    /// The server's word on `part`: `shown`, or none to give it back.
    pub(super) fn order(&mut self, part: u64, shown: Option<bool>) {
        if let Some(kept) = self.parts.get_mut(&part) {
            kept.wanted = shown;
            kept.rounds = 0;
        } else if shown.is_some() && self.parts.len() < MAX_PARTS {
            let (wanted, before, rounds) = (shown, None, 0);
            self.parts.insert(
                part,
                Part {
                    wanted,
                    before,
                    rounds,
                },
            );
        }
    }

    /// Every part goes back to what the game had.
    pub(super) fn give_back_all(&mut self) {
        for part in self.parts.values_mut() {
            part.wanted = None;
            part.rounds = 0;
        }
    }

    /// The next [`PARTS_A_FRAME`] parts put right, from where the last frame stopped.
    pub(super) fn step(&mut self, game: &impl Parts) {
        let keys: Vec<u64> = self
            .parts
            .range(self.next..)
            .chain(self.parts.range(..self.next))
            .map(|(key, _)| *key)
            .take(PARTS_A_FRAME)
            .collect();
        for key in keys {
            self.next = key.wrapping_add(1);
            let keep = self
                .parts
                .get_mut(&key)
                .is_some_and(|part| settle(game, key, part));
            if !keep {
                self.parts.remove(&key);
            }
        }
    }
}

/// Put part `key` right in the game; whether it is still to be kept.
fn settle(game: &impl Parts, key: u64, part: &mut Part) -> bool {
    let now = game.shown(key);
    let before = *part.before.get_or_insert(now);
    let Some(target) = part.wanted.or(before) else {
        // Given back, and the game never said what it had: left as it is.
        return false;
    };
    if now == Some(target) {
        return part.wanted.is_some();
    }
    if part.wanted.is_none() {
        part.rounds += 1;
        if part.rounds > GIVE_BACK_ROUNDS {
            return false;
        }
    }
    game.set(key, target);
    true
}

/// The parts as this game keeps them.
static KEPT: Mutex<Kept> = Mutex::new(Kept {
    parts: BTreeMap::new(),
    next: 0,
});

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// From the session thread: the server's map part orders of one turn.
pub(crate) fn orders(received: &[Order]) {
    let mut kept = kept();
    for order in received {
        if let Order::MapPart(part) = order {
            kept.order(part.part, part.shown);
        }
    }
}

/// The session ended: every part goes back to what this game had.
pub(crate) fn clear() {
    kept().give_back_all();
}

/// Whether a part a server changed is still kept (given back ones until the game shows them so).
pub(crate) fn holds() -> bool {
    !kept().parts.is_empty()
}

/// Once a frame: a few kept parts put right.
pub(crate) fn tick(game: &Game) {
    kept().step(&InGame(game));
}

/// The parts of this game, through its natives.
struct InGame<'a>(&'a Game<'a>);

impl Parts for InGame<'_> {
    fn shown(&self, part: u64) -> Option<bool> {
        let results = self
            .0
            .call(native!("IS_IPL_ACTIVE_HASH"), &[json!(part as i64)])?;
        results.into_iter().next()?.as_bool()
    }

    fn set(&self, part: u64, shown: bool) {
        let key = [json!(part as i64)];
        if shown {
            self.0.run(native!("REQUEST_IPL_HASH"), &key);
        } else {
            self.0.run(native!("REMOVE_IPL_HASH"), &key);
        }
    }
}

#[cfg(test)]
#[path = "map_parts_tests.rs"]
mod tests;

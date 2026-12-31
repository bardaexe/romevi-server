// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's card with a car's make and name, shown over the minimap when the player gets into a
//! car, taken off the screen the way [`super`] takes the other elements off: its node of
//! visibility rules has an "any of" rule, and that condition's count made 0 leaves nothing that
//! can show the card.
//!
//! Unlike the other elements, nothing tells this card's layout but its slot, and even that is a
//! lead ([`VEHICLE_NAME_SLOT`]). So nothing else is assumed: the node must be a visibility node
//! that says it is in that slot, with a few rules ([`MAX_RULES`]); exactly one of them must be an
//! "any of" rule, whose condition has the game's vtable and an array on the heap. The game's
//! count is learnt the first time it is seen ([`Card`]): not 0 and at most [`MAX_CONDITIONS`].
//! Hiding writes 0, showing writes that count back. Anything else (no such node, none or several
//! "any of" rules, a count that is neither) is left alone, with the reason returned.

use super::{ANY_OF_VTABLE, Applied, MANAGER, MANAGER_NODES, Missing, POINTER, State};
use super::{condition, node, rule};
use crate::image::{HEAP, Image};

/// The card's slot in the HUD manager. A lead, not read in the game yet: it lines up with the
/// numbering of the slots known for the other elements (cash 5, bank 7, focus 60, health 62,
/// stamina 63). A wrong slot finds a node that fails the checks, and nothing is written.
pub const VEHICLE_NAME_SLOT: u32 = 31;

/// The most rules the card's node may have for them to be looked through. A bound on what is read,
/// not the game's number: the other elements' nodes have 1 to 3.
pub const MAX_RULES: u16 = 8;

/// The most conditions the card's "any of" condition may have for its count to be learnt as the
/// game's. A bound, not the game's number: the other elements' conditions have 9 to 14.
pub const MAX_CONDITIONS: u16 = 64;

/// Guarded reads of the game's memory: the image in the game, bytes a test lays out.
pub trait Reads {
    /// `N` bytes at `address`; `None` when any is not readable.
    fn bytes<const N: usize>(&self, address: u64) -> Option<[u8; N]>;
    /// The address of `offset` in the game's image.
    fn at(&self, offset: u64) -> u64;
}

impl Reads for Image {
    fn bytes<const N: usize>(&self, address: u64) -> Option<[u8; N]> {
        self.read::<N>(address)
    }

    fn at(&self, offset: u64) -> u64 {
        Image::at(self, offset)
    }
}

/// A pointer read at `address`, when it points into the heap.
fn pointer(memory: &impl Reads, address: u64) -> Option<u64> {
    memory
        .bytes::<8>(address)
        .map(u64::from_le_bytes)
        .filter(|at| HEAP.contains(at))
}

fn read_u32(memory: &impl Reads, address: u64) -> Option<u32> {
    memory.bytes::<4>(address).map(u32::from_le_bytes)
}

fn read_u16(memory: &impl Reads, address: u64) -> Option<u16> {
    memory.bytes::<2>(address).map(u16::from_le_bytes)
}

/// The card's node: its rules' array and how many there are, when it is a visibility node that
/// says it is in [`VEHICLE_NAME_SLOT`] and has 1 to [`MAX_RULES`] rules.
fn card_node(memory: &impl Reads) -> Result<(u64, u16), Missing> {
    let manager = pointer(memory, memory.at(MANAGER)).ok_or(Missing::Manager)?;
    let slot_at = manager + MANAGER_NODES + u64::from(VEHICLE_NAME_SLOT) * POINTER;
    let node = pointer(memory, slot_at).ok_or(Missing::Node)?;
    let kind = read_u32(memory, node + node::KIND);
    let slot = read_u32(memory, node + node::SLOT);
    let rules = read_u16(memory, node + node::RULE_COUNT).filter(|count| *count > 0);
    match rules {
        Some(count)
            if kind == Some(node::VISIBILITY)
                && slot == Some(VEHICLE_NAME_SLOT)
                && count <= MAX_RULES =>
        {
            Ok((
                pointer(memory, node + node::RULES).ok_or(Missing::Node)?,
                count,
            ))
        }
        _ => Err(Missing::Node),
    }
}

/// The one "any of" rule among `count` rules at `rules`: none, several or one that cannot be read
/// is [`Missing::Rule`].
fn any_of_rule(memory: &impl Reads, rules: u64, count: u16) -> Result<u64, Missing> {
    let mut found = None;
    for index in 0..u64::from(count) {
        let rule = pointer(memory, rules + index * POINTER).ok_or(Missing::Rule)?;
        let kind = read_u32(memory, rule + rule::KIND).ok_or(Missing::Rule)?;
        if kind == rule::ANY_OF {
            if found.is_some() {
                return Err(Missing::Rule);
            }
            found = Some(rule);
        }
    }
    found.ok_or(Missing::Rule)
}

/// The address of the card's count, and the count, while the game has its HUD and every check
/// passes.
pub fn find(memory: &impl Reads) -> Result<(u64, u16), Missing> {
    let (rules, count) = card_node(memory)?;
    let rule = any_of_rule(memory, rules, count)?;
    let condition = pointer(memory, rule + rule::CONDITION).ok_or(Missing::Rule)?;
    let vtable = memory.bytes::<8>(condition).map(u64::from_le_bytes);
    if vtable != Some(memory.at(ANY_OF_VTABLE))
        || pointer(memory, condition + condition::ARRAY).is_none()
    {
        return Err(Missing::Condition);
    }
    let at = condition + condition::COUNT;
    Ok((at, read_u16(memory, at).ok_or(Missing::Condition)?))
}

/// The card's count as the game keeps it, learnt the first time it is seen and kept for the
/// process (the game makes its HUD again with the same conditions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Card {
    game: Option<u16>,
}

impl Card {
    /// A card whose count is not known yet.
    pub const fn new() -> Self {
        Self { game: None }
    }

    /// The game's count, once learnt.
    pub fn game_count(&self) -> Option<u16> {
        self.game
    }

    /// Learn `count` as the game's when none is known yet and it is one the game could have: not
    /// 0 and at most [`MAX_CONDITIONS`].
    pub fn learn(&mut self, count: u16) {
        if self.game.is_none() && (1..=MAX_CONDITIONS).contains(&count) {
            self.game = Some(count);
        }
    }

    /// What `count` says: the game's is shown, 0 hidden (only once the game's is known), anything
    /// else unknown.
    pub fn state(&self, count: u16) -> State {
        match self.game {
            Some(game) if count == game => State::Shown,
            Some(_) if count == 0 => State::Hidden,
            _ => State::Unknown,
        }
    }

    /// The count to write for `want`, when the count found is one it can go from.
    pub fn change(&self, count: u16, want: State) -> Option<u16> {
        match (self.state(count), want, self.game) {
            (State::Shown, State::Hidden, _) => Some(0),
            (State::Hidden, State::Shown, Some(game)) => Some(game),
            _ => None,
        }
    }
}

/// Put the card in state `want` (`Shown` or `Hidden`), if every check passes, learning the game's
/// count into `card` on first sight.
///
/// # Safety
/// On the game's main thread, where the game draws its HUD from, so the count does not change
/// while the game reads the array.
pub unsafe fn apply(image: &Image, card: &mut Card, want: State) -> Applied {
    let (at, count) = match find(image) {
        Ok(found) => found,
        Err(missing) => return Applied::Missing(missing),
    };
    card.learn(count);
    if card.state(count) == want {
        return Applied::Already(want);
    }
    let Some(new) = card.change(count, want) else {
        return Applied::Unexpected(count);
    };
    if !crate::memory::writable(at) {
        return Applied::ReadOnly;
    }
    // SAFETY: the address was just read as the count of the card's only "any of" condition,
    // found through the HUD manager with every check passed, in committed writable memory; two
    // bytes, on the thread the HUD is drawn from.
    unsafe { std::ptr::write_volatile(at as *mut u16, new) };
    match image.read::<2>(at).map(u16::from_le_bytes) {
        Some(now) if card.state(now) == want => Applied::Changed(want),
        Some(now) => Applied::Unexpected(now),
        None => Applied::Missing(Missing::Condition),
    }
}

#[cfg(test)]
#[path = "vehicle_name_tests.rs"]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Parts of the game's own HUD taken off the screen: the cash, the bank, the health bar, the stamina
//! bar and the focus bar ([`Element`]), and the card with a car's make and name
//! ([`vehicle_name`]), whose layout is learnt from the game rather than known.
//!
//! The game's HUD manager keeps, per HUD element, a node of visibility rules. One rule of each
//! node is an "any of" condition: the element shows while one of its conditions holds. The
//! condition keeps its conditions as an array (a pointer, then a 16-bit count). With the count
//! made 0 the condition has nothing that can hold, so the element stays hidden; the count put
//! back, the game decides again as before. Only the count changes: the array and every condition
//! in it stay where the game put them.
//!
//! Finding the condition: the manager (a pointer in the image, [`MANAGER`]) holds the nodes by
//! slot; the node says its kind, its slot and how many rules it has; the rule says its kind and
//! points at the condition, whose type (its vtable, [`ANY_OF_VTABLE`]) is checked. Nothing is
//! written unless every check passes and the count is exactly the game's or exactly 0. Anything
//! else is left alone.
//!
//! The manager's and the vtable's offsets hold for the supported build only
//! ([`crate::image::SUPPORTED_BLAKE3`]); what hiding does on the screen needs checking in the
//! game.

// The nodes' slots, rule counts, the rule of each that shows its element and that rule's number
// of conditions (the `Element`s' layouts) are from KeepMyHUD v1.0.1
// (https://github.com/neocromicon/KeepMyHUD). MIT, Copyright (c) 2026 neocromicon; the notice is
// in `NOTICE.md`.

pub mod vehicle_name;

use crate::image::{HEAP, Image};

/// The HUD manager: a pointer in the image's data (offset from the image base).
const MANAGER: u64 = 0x78A_EED0;
/// The vtable of the "any of" condition (offset from the image base).
const ANY_OF_VTABLE: u64 = 0x61B_0E60;

/// Where the manager keeps its nodes, one pointer per slot.
const MANAGER_NODES: u64 = 0x20;
/// Bytes per node pointer.
const POINTER: u64 = 8;

/// What a node keeps.
mod node {
    /// Its kind (u32): [`VISIBILITY`] for an element's visibility rules.
    pub const KIND: u64 = 0x8;
    /// Its own slot (u32), as the manager holds it.
    pub const SLOT: u64 = 0xC;
    /// A pointer to its rules (one pointer per rule).
    pub const RULES: u64 = 0x10;
    /// How many rules it has (u16).
    pub const RULE_COUNT: u64 = 0x18;
    /// The kind of a node of an element's visibility rules.
    pub const VISIBILITY: u32 = 8;
}

/// What a rule keeps.
mod rule {
    /// Its kind (u32): [`ANY_OF`] for a rule decided by an "any of" condition.
    pub const KIND: u64 = 0x0;
    /// A pointer to its condition.
    pub const CONDITION: u64 = 0x8;
    /// The kind of a rule decided by an "any of" condition.
    pub const ANY_OF: u32 = 4;
}

/// What an "any of" condition keeps: its conditions, an array of pointers and their count.
mod condition {
    /// The array's pointer.
    pub const ARRAY: u64 = 0x8;
    /// The array's count (u16): what is made 0.
    pub const COUNT: u64 = 0x10;
}

/// A part of the HUD this module can hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    /// The cash.
    Cash,
    /// The bank balance.
    Bank,
    /// The health bar.
    Health,
    /// The stamina bar.
    Stamina,
    /// The focus bar (the player's special ability).
    Focus,
}

/// Where an element's condition is: its node's slot and rule count, the rule that shows it, and
/// how many conditions that rule's condition has in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub slot: u32,
    pub rules: u16,
    pub shown_by: u16,
    pub conditions: u16,
}

impl Element {
    pub const ALL: [Element; 5] = [
        Element::Cash,
        Element::Bank,
        Element::Health,
        Element::Stamina,
        Element::Focus,
    ];

    /// The element's name, for the log.
    pub fn name(self) -> &'static str {
        match self {
            Element::Cash => "cash",
            Element::Bank => "bank",
            Element::Health => "health bar",
            Element::Stamina => "stamina bar",
            Element::Focus => "focus bar",
        }
    }

    /// Where its condition is (KeepMyHUD v1.0.1's layouts on this build).
    pub fn layout(self) -> Layout {
        let (slot, rules, shown_by, conditions) = match self {
            Element::Cash => (5, 1, 0, 14),
            Element::Bank => (7, 2, 1, 13),
            Element::Health => (62, 2, 1, 10),
            Element::Stamina => (63, 3, 2, 11),
            Element::Focus => (60, 3, 2, 9),
        };
        Layout {
            slot,
            rules,
            shown_by,
            conditions,
        }
    }
}

/// What the condition's count says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The game's own: the element shows when the game wants it.
    Shown,
    /// Ours: the element never shows.
    Hidden,
    /// Neither: left alone.
    Unknown,
}

/// What a count says for `element`.
pub fn state(element: Element, count: u16) -> State {
    if count == element.layout().conditions {
        State::Shown
    } else if count == 0 {
        State::Hidden
    } else {
        State::Unknown
    }
}

/// The count to write for `want`, when the count found is one it can go from.
pub fn change(element: Element, count: u16, want: State) -> Option<u16> {
    match (state(element, count), want) {
        (State::Shown, State::Hidden) => Some(0),
        (State::Hidden, State::Shown) => Some(element.layout().conditions),
        _ => None,
    }
}

/// Why an element's condition was not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("the game has no HUD manager now")]
    Manager,
    #[error("the element's node is not there or not laid out as expected")]
    Node,
    #[error("the element's rule is not laid out as expected")]
    Rule,
    #[error("the element's condition is not the game's \"any of\"")]
    Condition,
}

/// The address of `element`'s count, and the count, while the game has its HUD.
pub fn condition(image: &Image, element: Element) -> Result<(u64, u16), Missing> {
    let layout = element.layout();
    let pointer = |address: u64| image.read_u64(address).filter(|at| HEAP.contains(at));
    let manager = pointer(image.at(MANAGER)).ok_or(Missing::Manager)?;
    let node =
        pointer(manager + MANAGER_NODES + u64::from(layout.slot) * POINTER).ok_or(Missing::Node)?;
    let kind = image.read_u32(node + node::KIND);
    let slot = image.read_u32(node + node::SLOT);
    let rules = image
        .read::<2>(node + node::RULE_COUNT)
        .map(u16::from_le_bytes);
    if kind != Some(node::VISIBILITY) || slot != Some(layout.slot) || rules != Some(layout.rules) {
        return Err(Missing::Node);
    }
    let rules = pointer(node + node::RULES).ok_or(Missing::Node)?;
    let rule = pointer(rules + u64::from(layout.shown_by) * POINTER).ok_or(Missing::Rule)?;
    if image.read_u32(rule + rule::KIND) != Some(rule::ANY_OF) {
        return Err(Missing::Rule);
    }
    let condition = pointer(rule + rule::CONDITION).ok_or(Missing::Rule)?;
    if image.read_u64(condition) != Some(image.at(ANY_OF_VTABLE))
        || pointer(condition + condition::ARRAY).is_none()
    {
        return Err(Missing::Condition);
    }
    let count = image
        .read::<2>(condition + condition::COUNT)
        .map(u16::from_le_bytes)
        .ok_or(Missing::Condition)?;
    Ok((condition + condition::COUNT, count))
}

/// What [`apply`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// It already was as wanted.
    Already(State),
    /// Changed to the state wanted.
    Changed(State),
    /// The game has no such element now (no HUD yet, or not laid out as expected).
    Missing(Missing),
    /// The count is neither the game's nor ours: nothing written.
    Unexpected(u16),
    /// The memory cannot be written: nothing written.
    ReadOnly,
}

/// Put `element` in state `want` (`Shown` or `Hidden`), if every check passes.
///
/// # Safety
/// On the game's main thread, where the game draws its HUD from, so the count does not change
/// while the game reads the array.
pub unsafe fn apply(image: &Image, element: Element, want: State) -> Applied {
    let (at, count) = match condition(image, element) {
        Ok(found) => found,
        Err(missing) => return Applied::Missing(missing),
    };
    if state(element, count) == want {
        return Applied::Already(want);
    }
    let Some(new) = change(element, count, want) else {
        return Applied::Unexpected(count);
    };
    if !crate::memory::writable(at) {
        return Applied::ReadOnly;
    }
    // SAFETY: the address was just read as the count of the element's condition, found through
    // the HUD manager with every check passed, in committed writable memory; two bytes, on the
    // thread the HUD is drawn from.
    unsafe { std::ptr::write_volatile(at as *mut u16, new) };
    match image.read::<2>(at).map(u16::from_le_bytes) {
        Some(now) if state(element, now) == want => Applied::Changed(want),
        Some(now) => Applied::Unexpected(now),
        None => Applied::Missing(Missing::Condition),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_says_shown_hidden_or_unknown() {
        for element in Element::ALL {
            let game = element.layout().conditions;
            assert_eq!(state(element, game), State::Shown, "{}", element.name());
            assert_eq!(state(element, 0), State::Hidden);
            assert_eq!(state(element, game + 1), State::Unknown);
            assert_eq!(state(element, 1), State::Unknown);
        }
    }

    #[test]
    fn only_the_game_s_count_and_zero_are_changed() {
        let cash = Element::Cash;
        assert_eq!(change(cash, 14, State::Hidden), Some(0));
        assert_eq!(change(cash, 0, State::Shown), Some(14));
        // Already as wanted, or not what either should be: nothing to write.
        assert_eq!(change(cash, 14, State::Shown), None);
        assert_eq!(change(cash, 0, State::Hidden), None);
        assert_eq!(change(cash, 13, State::Hidden), None);
        assert_eq!(change(cash, 13, State::Shown), None);
        assert_eq!(change(cash, 14, State::Unknown), None);
        // Each element gives back its own count.
        assert_eq!(change(Element::Bank, 0, State::Shown), Some(13));
        assert_eq!(change(Element::Health, 0, State::Shown), Some(10));
        assert_eq!(change(Element::Stamina, 0, State::Shown), Some(11));
        assert_eq!(change(Element::Focus, 0, State::Shown), Some(9));
    }

    #[test]
    fn every_element_has_its_own_slot() {
        let mut slots: Vec<u32> = Element::ALL.iter().map(|e| e.layout().slot).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), Element::ALL.len());
        for element in Element::ALL {
            let layout = element.layout();
            assert!(layout.shown_by < layout.rules, "{}", element.name());
            assert!(layout.conditions > 0);
        }
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 48e6c2d6 (its main
// branch): `mods/sixm/src/wallet.rs` (`each_group`, `stacks`, `bank_stacks`), which follows
// VISE's `VISE::_ADD_CASH` (https://github.com/letilav0/VISE, core/src/cash.cpp, MIT). Changed
// by the ROME VI contributors, 2026: the stacks are added up and the first few kept as they are
// walked, in a list of fixed size, instead of every item collected first; memory the game owns
// is read with the runtime's guarded read.

//! Every cash stack of a bucket, walked with the game's own item walk and a closure of ours. The
//! game's quantity sum counts only the first stack of each group, while its HUD, its ATMs and its
//! bank app show every stack: a bank can hold hundreds of them. The walk adds them all up, and
//! keeps the first ones that hold money for a take ([`sites::STACKS_PER_TAKE`]).

use crate::image::{Image, LOWEST_ADDRESS};

use super::calls::Call;
use super::sites::{self, FindFirst};

type ItemDefinition = unsafe extern "C" fn(u32) -> u64;
type ForEach = unsafe extern "C" fn(u64, u64, *mut FindFirst);

/// What the walk found: every stack added up, and the first ones that hold money.
pub(super) struct Stacks {
    /// Every stack's quantity added, within the game's most.
    pub(super) total: i64,
    /// The first stacks that hold money, each the item's address and its quantity.
    first: [(u64, i64); sites::STACKS_PER_TAKE],
    kept: usize,
}

impl Stacks {
    pub(super) fn new() -> Self {
        Self {
            total: 0,
            first: [(0, 0); sites::STACKS_PER_TAKE],
            kept: 0,
        }
    }

    /// One stack found: added up, and kept while there is room and it holds money.
    fn found(&mut self, item: u64, quantity: i64) {
        let quantity = quantity.clamp(0, sites::MOST);
        self.total = self.total.saturating_add(quantity).min(sites::MOST);
        if quantity > 0 && self.kept < sites::STACKS_PER_TAKE {
            self.first[self.kept] = (item, quantity);
            self.kept += 1;
        }
    }

    /// The first stacks that hold money, in the order the game keeps them.
    pub(super) fn first(&self) -> &[(u64, i64)] {
        &self.first[..self.kept]
    }
}

/// The walk's closure call: each item of the group the game hands it, found. Always goes on to
/// the next group.
///
/// # Safety
/// Called by the game's item walk, with `closure` its copy of the one [`walk`] made (whose first
/// word points to the walk's [`Stacks`]) and `group` the game's own.
unsafe extern "C" fn each_group(closure: *mut FindFirst, group: u64, _key: u32) -> u8 {
    const GO_ON: u8 = 1;
    let Some(image) = Image::get() else {
        return GO_ON;
    };
    // SAFETY: the caller's promise; the walk's `Stacks` lives through the walk.
    let stacks = unsafe { &mut *(*closure).out_item.cast::<Stacks>() };
    let (Some(items), Some(count)) = (
        image.read_u64(group + sites::GROUP_ITEMS),
        image
            .read::<2>(group + sites::GROUP_COUNT)
            .map(u16::from_le_bytes),
    ) else {
        return GO_ON;
    };
    for index in 0..u64::from(count) {
        let Some(item) = image
            .read_u64(items + index * size_of::<u64>() as u64)
            .filter(|item| *item >= LOWEST_ADDRESS)
        else {
            continue;
        };
        if let Some(quantity) = image.read_u64(item + sites::QUANTITY) {
            stacks.found(item, quantity as i64);
        }
    }
    GO_ON
}

/// Every cash stack of `pathset`, found into `stacks`.
///
/// # Safety
/// From the guarded call, under the native lock, with `inventory` the local player's and the
/// functions of [`sites::WRITE`] checked.
pub(super) unsafe fn walk(call: &Call, inventory: u64, pathset: u32, stacks: &mut Stacks) {
    // SAFETY: the caller's promise.
    let definition: ItemDefinition = unsafe { call.function(sites::ITEM_DEFINITION.rva) };
    // SAFETY: as above.
    let found_definition = unsafe { definition(pathset) };
    if found_definition < LOWEST_ADDRESS {
        return;
    }
    let mut closure = FindFirst {
        out_item: (stacks as *mut Stacks).cast(),
        key_filter: 0,
        name_hash: sites::CURRENCY_CASH,
        padding: [0; sites::FIND_PADDING],
        callback: each_group as *const () as u64,
        copy: call.base + sites::CALLBACK_COPY.rva,
        destroy: call.base + sites::CALLBACK_DESTROY.rva,
        tail: 0,
    };
    // SAFETY: as above; the closure and `stacks` live through the call.
    let for_each: ForEach = unsafe { call.function(sites::FOR_EACH.rva) };
    // SAFETY: as above.
    unsafe { for_each(inventory, found_definition, &raw mut closure) };
}

/// Every cash stack of the bank's two pathsets.
///
/// # Safety
/// As [`walk`].
pub(super) unsafe fn bank(call: &Call, inventory: u64) -> Stacks {
    let mut stacks = Stacks::new();
    // SAFETY: the caller's promise.
    unsafe {
        walk(call, inventory, sites::PATHSET_BANK, &mut stacks);
        walk(call, inventory, sites::PATHSET_BANK_SECONDARY, &mut stacks);
    }
    stacks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stack_is_added_and_the_first_with_money_are_kept() {
        let mut stacks = Stacks::new();
        stacks.found(0x1000, 0);
        stacks.found(0x2000, 500);
        stacks.found(0x3000, -20);
        for index in 0..sites::STACKS_PER_TAKE as u64 {
            stacks.found(0x4000 + index, 10);
        }
        assert_eq!(stacks.total, 500 + 10 * sites::STACKS_PER_TAKE as i64);
        assert_eq!(stacks.first().len(), sites::STACKS_PER_TAKE);
        assert_eq!(stacks.first()[0], (0x2000, 500));
        stacks.found(0x9000, sites::MOST);
        assert_eq!(stacks.total, sites::MOST, "never past the game's most");
    }
}

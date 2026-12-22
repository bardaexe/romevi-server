// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 48e6c2d6 (its main
// branch): `mods/sixm/src/bank.rs` (`remove`) and `mods/sixm/src/wallet.rs` (`split_take`,
// `take`), which FasterMP says follow VISE's notes (https://github.com/letilav0/VISE, MIT).
// Changed by the ROME VI contributors, 2026: the stacks come from one walk that also adds them
// up (`stacks.rs`); memory the game owns is read with the runtime's guarded read; the answer is
// how much the game was handed, and an error says what refused it.

//! Money taken out of the game's bank the game's own way: its remove transaction on one stack of
//! the bank's money, by the stack's item id, as it takes any item out. A bank transaction with a
//! negative part is taken and ignored, and a stack written by hand makes the game refuse every
//! bank transaction until it is loaded again, so this is the only way out. The game books each
//! removal a moment later, on its own time. Read from the title for build 1.0.2.1; that the
//! balance falls and the game's own bank still works afterwards needs checking in the game.

use crate::image::{Image, LOWEST_ADDRESS};

use super::Error;
use super::calls::Call;
use super::sites::{self, ItemId};
use super::stacks;

type Remove = unsafe extern "C" fn(u64, *mut u32, *const u8, u64, u32);

/// Which stacks give how much of `amount`: each at most what it holds, in order. Less than
/// `amount` in all when the stacks hold less.
pub(super) fn split(quantities: &[i64], amount: i64) -> Vec<(usize, i64)> {
    let mut left = amount;
    let mut parts = Vec::new();
    for (index, quantity) in quantities.iter().enumerate() {
        if left <= 0 {
            break;
        }
        let part = (*quantity).min(left);
        if part > 0 {
            parts.push((index, part));
            left -= part;
        }
    }
    parts
}

/// `amount` taken out of the bank, from its first stacks that hold money: how much the game was
/// handed, which is less when those stacks hold less (the next write takes the rest).
///
/// # Safety
/// From the guarded call, under the native lock, with `inventory` the local player's and the
/// functions of [`sites::WRITE`] and [`sites::BANK_TAKE`] checked.
pub(super) unsafe fn take(
    call: &Call,
    image: &Image,
    inventory: u64,
    amount: i64,
) -> Result<i64, Error> {
    let query = image
        .read_u64(inventory + sites::INVENTORY_QUERY)
        .filter(|query| *query >= LOWEST_ADDRESS)
        .ok_or(Error::NotReady)?;
    let none = image
        .read_u32(call.base + sites::NO_TRANSACTION_ID)
        .ok_or(Error::NotReady)?;
    // The stacks are found and taken from in one hold of the lock: once it is let go the game
    // may free or move them.
    // SAFETY: the caller's promise.
    let stacks = unsafe { stacks::bank(call, inventory) };
    let quantities: Vec<i64> = stacks
        .first()
        .iter()
        .map(|(_, quantity)| *quantity)
        .collect();
    let parts = split(&quantities, amount);
    if parts.is_empty() {
        return Err(Error::BankEmpty);
    }
    let mut taken: i64 = 0;
    for (index, part) in parts {
        let (item, _) = stacks.first()[index];
        // SAFETY: the caller's promise; `item` was found in this hold of the lock.
        match unsafe { remove(call, image, query, none, item, part) } {
            Ok(()) => taken += part,
            Err(error) if taken == 0 => return Err(error),
            // What already went to the game is counted, so it is never told as the game's own.
            Err(_) => break,
        }
    }
    Ok(taken)
}

/// `part` of the stack at `item` handed to the game's remove transaction.
///
/// # Safety
/// As [`take`], with `item` a stack found in the same hold of the lock.
unsafe fn remove(
    call: &Call,
    image: &Image,
    query: u64,
    none: u32,
    item: u64,
    part: i64,
) -> Result<(), Error> {
    let id = image
        .read::<{ sites::ITEM_ID_SIZE }>(item + sites::ITEM_ID)
        .map(ItemId)
        .ok_or(Error::NotReady)?;
    let mut transaction = none;
    // SAFETY: the caller's promise; `transaction` and `id` live through the call.
    unsafe {
        let remove: Remove = call.function(sites::BANK_REMOVE.rva);
        remove(
            query,
            &raw mut transaction,
            id.0.as_ptr(),
            part as u64,
            sites::PAY_CREDIT_REASON,
        );
    }
    if transaction == none {
        return Err(Error::TakeRefused);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_take_comes_from_the_first_stacks_each_giving_what_it_holds() {
        assert_eq!(split(&[200, 1_000], 500), vec![(0, 200), (1, 300)]);
        assert_eq!(split(&[0, 1_000], 500), vec![(1, 500)]);
        assert_eq!(
            split(&[100, 50], 500),
            vec![(0, 100), (1, 50)],
            "what they hold"
        );
        assert_eq!(split(&[100], 100), vec![(0, 100)]);
        assert!(split(&[], 500).is_empty());
        assert!(split(&[100], 0).is_empty());
    }
}

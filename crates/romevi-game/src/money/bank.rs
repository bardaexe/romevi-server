// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 439c426f (the branch of
// its pull request 1064 before the merge, which left the bank out): `mods/sixm/src/wallet.rs`
// (`bank_credit`, and `add_bank`'s refusal to take), which follows VISE's `VISE::_BANK_CREDIT`
// (https://github.com/letilav0/VISE, core/src/cash.cpp, MIT) and ACDevkit's Kerosene
// (https://github.com/ACDevkit/Kerosene, src/wallet.cpp, MIT). Changed by the ROME VI
// contributors, 2026: the bank is set to a total (the server's) rather than changed by an
// amount; the transaction is split in steps (made ready, offered, booked, closed); memory the
// game owns is read with the runtime's guarded read; the answer is the bank before, moved by
// what the game was handed. Lowering the bank (`take.rs`) is from FasterMP's later commit
// 48e6c2d6.

//! The bank set the game's own way. Raised: a bank ("BuckMe") transaction, the slots the game
//! offers for the amount booked into it, and the transaction committed. The game offers only as
//! much as its tiers have room for (that room grows with the game's story), so the bank may take
//! less than was asked, or nothing. Lowered: the game's remove transaction on the bank's stacks
//! (`take.rs`), a few stacks a write.
//!
//! The game books either a moment later, on its own time, so the answer is what the wallet and
//! the bank will hold once it has: the bank before, moved by what the game was handed. Read
//! from the title for build 1.0.2.1; whether the booking holds and how much room a player's bank
//! has needs checking in the game.

use crate::image::{Image, LOWEST_ADDRESS};

use super::calls::{Call, held, tell_hud};
use super::sites::{self, Change, ItemId, SlotList};
use super::{Error, Held, take};

type InventoryReady = unsafe extern "C" fn(u32, u64) -> u32;
type ItemDefinition = unsafe extern "C" fn(u32) -> u64;
type NewTransaction = unsafe extern "C" fn(u64, u32, u8, u32) -> u64;
type FindSlots = unsafe extern "C" fn(u64, u32, i64, *mut SlotList, u64, u64) -> u8;
type MakeChange =
    unsafe extern "C" fn(*mut u8, u32, i64, *const u8, u32, u8, u32, *const u8, u64, u8);
type AddChange = unsafe extern "C" fn(u64, *mut u8, u8);
type FreeChange = unsafe extern "C" fn(*mut u8);
type Commit = unsafe extern "C" fn(u64, *mut u32, *mut u64);
type Free = unsafe extern "C" fn(*mut u8);
type DeleteTransaction = unsafe extern "C" fn(u64, u32);

/// What a bank transaction of the local player's inventory needs, read once.
struct Account {
    query: u64,
    /// The transaction id that says "not booked".
    none: u32,
    no_item: ItemId,
    definition: u64,
}

/// The bank set to `call.total` (within the game's most): raised through the game's own bank
/// transaction (and the HUD told), or lowered through its remove transaction when `call.take`.
/// What the wallet and the bank will hold once the game has booked it.
///
/// # Safety
/// From the guarded call, under the native lock, with `inventory` the local player's and the
/// functions of [`sites::READ`], [`sites::WRITE`], [`sites::PAY_CREDIT`] and [`sites::BANK`]
/// checked ([`sites::BANK_TAKE`] when `call.take`, [`sites::HUD`] when `call.hud`).
pub(super) unsafe fn write(call: &Call, inventory: u64) -> Result<Held, Error> {
    let image = Image::get().ok_or(Error::Unavailable)?;
    // SAFETY: the caller's promise.
    let before = unsafe { held(call, inventory) };
    let after = call.total.clamp(0, sites::MOST);
    if after == before.bank {
        return Ok(before);
    }
    if after < before.bank {
        if !call.take {
            return Err(Error::Unavailable);
        }
        // SAFETY: as above.
        let taken = unsafe { take::take(call, image, inventory, before.bank - after)? };
        return Ok(Held {
            bank: before.bank - taken,
            ..before
        });
    }
    // SAFETY: as above.
    unsafe {
        let account = ready(call, image, inventory)?;
        let booked = credit(call, image, &account, after - before.bank)?;
        if call.hud {
            tell_hud(call);
        }
        Ok(Held {
            bank: before.bank.saturating_add(booked).min(sites::MOST),
            ..before
        })
    }
}

/// The inventory's query, ids and bank definition, once the game says it takes transactions.
///
/// # Safety
/// As [`write`].
unsafe fn ready(call: &Call, image: &Image, inventory: u64) -> Result<Account, Error> {
    let (Some(id), Some(storage), Some(query), Some(none), Some(no_item)) = (
        image.read_u32(inventory + sites::INVENTORY_ID),
        image.read_u64(inventory + sites::INVENTORY_STORAGE),
        image.read_u64(inventory + sites::INVENTORY_QUERY),
        image.read_u32(call.base + sites::NO_TRANSACTION_ID),
        image.read::<{ sites::ITEM_ID_SIZE }>(call.base + sites::BANK_NO_ITEM_ID),
    ) else {
        return Err(Error::NotReady);
    };
    if query < LOWEST_ADDRESS {
        return Err(Error::NotReady);
    }
    // SAFETY: the caller's promise.
    unsafe {
        let takes: InventoryReady = call.function(sites::INVENTORY_READY.rva);
        if takes(id, storage) == 0 {
            return Err(Error::NotReady);
        }
        let definition: ItemDefinition = call.function(sites::ITEM_DEFINITION.rva);
        let definition = definition(sites::PATHSET_BANK);
        if definition < LOWEST_ADDRESS {
            return Err(Error::NotReady);
        }
        Ok(Account {
            query,
            none,
            no_item: ItemId(no_item),
            definition,
        })
    }
}

/// `amount` booked into the bank, as far as the slots the game offers take it: how much the game
/// was handed.
///
/// # Safety
/// As [`write`].
unsafe fn credit(call: &Call, image: &Image, account: &Account, amount: i64) -> Result<i64, Error> {
    // SAFETY: the caller's promise.
    unsafe {
        let begin: NewTransaction = call.function(sites::BANK_NEW_TRANSACTION.rva);
        let mut transaction = begin(account.query, sites::PAY_CREDIT_REASON, 0, 0);
        if transaction < LOWEST_ADDRESS {
            return Err(Error::Refused);
        }
        let mut slots = SlotList {
            capacity: sites::SLOTS_IN_PLACE as u32,
            count: 0,
            data: std::ptr::null_mut(),
            own: [0; sites::SLOTS_IN_PLACE * sites::SLOT_SIZE],
        };
        slots.data = slots.own.as_mut_ptr();
        let find: FindSlots = call.function(sites::BANK_FIND_SLOTS.rva);
        let offered = find(
            account.query,
            sites::CURRENCY_CASH,
            amount,
            &raw mut slots,
            account.definition,
            0,
        ) != 0;
        let booked = if offered {
            book(call, image, account, transaction, &slots)
        } else {
            0
        };
        let id = close(call, image, account, &mut transaction);
        if !slots.data.is_null() && slots.data != slots.own.as_mut_ptr() {
            let free: Free = call.function(sites::BANK_FREE.rva);
            free(slots.data);
        }
        match (id != account.none, booked) {
            (true, _) => Ok(booked),
            (false, 0) => Err(Error::BankNoRoom),
            (false, _) => Err(Error::Refused),
        }
    }
}

/// Each offered slot's part made into a change and put in the transaction: how much they take.
///
/// # Safety
/// As [`write`], with `transaction` begun and `slots` filled by the game.
unsafe fn book(
    call: &Call,
    image: &Image,
    account: &Account,
    transaction: u64,
    slots: &SlotList,
) -> i64 {
    let mut booked: i64 = 0;
    for index in 0..slots.count.min(sites::MOST_SLOTS) as usize {
        let slot = slots.data as u64 + (index * sites::SLOT_SIZE) as u64;
        let (Some(key), Some(key_second), Some(part), Some(slot_id)) = (
            image.read_u64(slot),
            image.read_u64(slot + sites::SLOT_KEY_SECOND),
            image
                .read_u64(slot + sites::SLOT_PART)
                .map(|part| part as i64),
            image.read_u32(slot + sites::SLOT_ID),
        ) else {
            continue;
        };
        if slot_id == 0 || key == 0 || key_second == 0 || part <= 0 {
            continue;
        }
        let mut change = Change([0; sites::CHANGE_SIZE]);
        // SAFETY: the caller's promise; `change` and the item id live through the calls.
        unsafe {
            let make: MakeChange = call.function(sites::BANK_MAKE_CHANGE.rva);
            let add: AddChange = call.function(sites::BANK_ADD_CHANGE.rva);
            let free: FreeChange = call.function(sites::BANK_FREE_CHANGE.rva);
            let change = change.0.as_mut_ptr();
            let item = account.no_item.0.as_ptr();
            let reason = sites::PAY_CREDIT_REASON;
            make(
                change,
                sites::CURRENCY_CASH,
                part,
                slot as *const u8,
                slot_id,
                0,
                reason,
                item,
                0,
                1,
            );
            add(transaction, change, 0);
            free(change);
        }
        booked = booked.saturating_add(part).min(sites::MOST);
    }
    booked
}

/// The transaction committed when it holds a change, or deleted when it holds none: its id,
/// [`Account::none`] when nothing was booked.
///
/// # Safety
/// As [`write`], with `transaction` begun.
unsafe fn close(call: &Call, image: &Image, account: &Account, transaction: &mut u64) -> u32 {
    let mut id = account.none;
    let changes = image
        .read_u32(*transaction + sites::TRANSACTION_CHANGES)
        .unwrap_or(0);
    // SAFETY: the caller's promise; `id` and `transaction` live through the calls.
    unsafe {
        if changes != 0 {
            let commit: Commit = call.function(sites::BANK_COMMIT.rva);
            commit(account.query, &raw mut id, transaction);
        } else if let Some(delete) = image
            .read_u64(*transaction)
            .filter(|table| *table >= LOWEST_ADDRESS)
            .and_then(|table| {
                image.read_u64(table + sites::TRANSACTION_DELETE_ENTRY * size_of::<u64>() as u64)
            })
            .filter(|entry| *entry >= LOWEST_ADDRESS)
        {
            let delete: DeleteTransaction = std::mem::transmute(delete as usize);
            delete(*transaction, sites::TRANSACTION_DELETE_FREES);
        }
    }
    id
}

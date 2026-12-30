// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7e580b64:
// `mods/sixm/src/wallet.rs` (`sum`, `read_with`, `wallet_item`, `tell_hud`, `add_cash`), which
// follows VISE's `VISE::_ADD_CASH` (https://github.com/letilav0/VISE, core/src/cash.cpp, MIT).
// Changed by the ROME VI contributors, 2026: one guarded call into the title does the whole read
// or write under the game's native lock, a fault ending the game as any native's does; the
// wallet is set to a total rather than changed by an amount; memory is read with the runtime's
// guarded read; the answer is the wallet and the bank read back after the change. The bank's
// call (`What::SetBank`) is ROME VI's, its transactions in `bank.rs` and `take.rs`; the bank is
// read over every stack (`stacks.rs`), as FasterMP's commit 48e6c2d6 reads it.

//! The calls into the title: the wallet and the bank read, or the wallet or the bank set, under
//! the game's native lock, as the natives that reach them are.

use std::ffi::c_void;

use crate::image::{Image, LOWEST_ADDRESS};

use super::sites::{self, FindFirst};
use super::{Error, Held, bank, first_stack, stacks};

/// What a call does.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Read,
    SetCash,
    SetBank,
}

/// One call into the title: the lock, what to do, and what comes back.
#[repr(C)]
pub(super) struct Call {
    lock: u64,
    acquire: u64,
    release: u64,
    /// The title's base: every function is at its offset from here.
    pub(super) base: u64,
    what: What,
    /// Whether the credit may make the wallet's cash item, the bank may be lowered, and the HUD
    /// may be told.
    credit: bool,
    pub(super) take: bool,
    pub(super) hud: bool,
    /// The wallet's or the bank's new total, for [`What::SetCash`] or [`What::SetBank`].
    pub(super) total: i64,
    /// What it came to.
    outcome: Result<Held, Error>,
}

type LocalInventory = unsafe extern "C" fn() -> u64;
type QuantitySum = unsafe extern "C" fn(u64, u32, u32) -> i64;
type ItemDefinition = unsafe extern "C" fn(u32) -> u64;
type ForEach = unsafe extern "C" fn(u64, u64, *mut FindFirst);
type PayCredit = unsafe extern "C" fn(u64, *mut u32, u32, i64, u32, *const u8);
type Total = unsafe extern "C" fn() -> i64;
type HudUpdated = unsafe extern "C" fn(i64, i64, i64, i64);

impl Call {
    /// The title's function at `rva`.
    ///
    /// # Safety
    /// `F` is the function's own type, and its entry bytes were checked.
    pub(super) unsafe fn function<F: Copy>(&self, rva: u64) -> F {
        let address = (self.base + rva) as usize;
        // SAFETY: the caller's promise; `F` is a function pointer of the same size as `usize`.
        unsafe { std::mem::transmute_copy::<usize, F>(&address) }
    }
}

unsafe extern "C" fn run(argument: *mut c_void) {
    // SAFETY: `argument` is a `Call` on its caller's stack, its functions the title's own, whose
    // entry bytes were checked; they are called as the title's natives call them, under its lock.
    unsafe {
        let call = &mut *argument.cast::<Call>();
        let acquire: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let release: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        acquire(call.lock);
        call.outcome = match call.what {
            What::Read => inventory(call).map(|inventory| held(call, inventory)),
            What::SetCash => inventory(call).and_then(|inventory| write_cash(call, inventory)),
            What::SetBank => inventory(call).and_then(|inventory| bank::write(call, inventory)),
        };
        release(call.lock);
    }
}

/// The local player's inventory.
///
/// # Safety
/// From [`run`].
unsafe fn inventory(call: &Call) -> Result<u64, Error> {
    // SAFETY: the caller's promise.
    let local: LocalInventory = unsafe { call.function(sites::LOCAL_INVENTORY.rva) };
    // SAFETY: as above.
    let inventory = unsafe { local() };
    if inventory < LOWEST_ADDRESS {
        return Err(Error::NoInventory);
    }
    Ok(inventory)
}

/// What one bucket holds.
///
/// # Safety
/// From [`run`], with `inventory` the local player's.
unsafe fn sum(call: &Call, inventory: u64, pathset: u32) -> i64 {
    // SAFETY: the caller's promise.
    let quantity_sum: QuantitySum = unsafe { call.function(sites::QUANTITY_SUM.rva) };
    // SAFETY: as above.
    unsafe { quantity_sum(inventory, sites::CURRENCY_CASH, pathset) }.max(0)
}

/// The wallet, and the bank over every stack of both of its pathsets, each within the game's
/// most.
///
/// # Safety
/// As [`sum`], with the functions of [`sites::WRITE`] checked.
pub(super) unsafe fn held(call: &Call, inventory: u64) -> Held {
    // SAFETY: the caller's promise.
    unsafe {
        Held {
            cash: sum(call, inventory, sites::PATHSET_WALLET).min(sites::MOST),
            bank: stacks::bank(call, inventory).total,
        }
    }
}

/// The wallet's first cash stack, or 0 when it has none yet.
///
/// # Safety
/// As [`sum`], with the functions of [`sites::WRITE`] checked.
unsafe fn first_item(call: &Call, inventory: u64) -> u64 {
    // SAFETY: the caller's promise.
    let definition: ItemDefinition = unsafe { call.function(sites::ITEM_DEFINITION.rva) };
    // SAFETY: as above.
    let found_definition = unsafe { definition(sites::PATHSET_WALLET) };
    if found_definition < LOWEST_ADDRESS {
        return 0;
    }
    let mut found: u64 = 0;
    let mut closure = FindFirst {
        out_item: &raw mut found,
        key_filter: 0,
        name_hash: sites::CURRENCY_CASH,
        padding: [0; sites::FIND_PADDING],
        callback: call.base + sites::FIND_FIRST.rva,
        copy: call.base + sites::CALLBACK_COPY.rva,
        destroy: call.base + sites::CALLBACK_DESTROY.rva,
        tail: 0,
    };
    // SAFETY: as above; the closure and `found` live through the call.
    let for_each: ForEach = unsafe { call.function(sites::FOR_EACH.rva) };
    // SAFETY: as above.
    unsafe { for_each(inventory, found_definition, &raw mut closure) };
    found
}

/// The wallet set to `call.total` (within the game's most): its first stack changed, or the
/// game's own credit when it has no cash item yet, which the game books and shows a moment
/// later; then the HUD told. What it holds then, or will hold once that credit is booked.
///
/// # Safety
/// As [`first_item`].
unsafe fn write_cash(call: &Call, inventory: u64) -> Result<Held, Error> {
    let image = Image::get().ok_or(Error::Unavailable)?;
    // SAFETY: the caller's promise.
    let before = unsafe { held(call, inventory) };
    let after = call.total.clamp(0, sites::MOST);
    if after == before.cash {
        return Ok(before);
    }
    // SAFETY: as above.
    let item = unsafe { first_item(call, inventory) };
    let quantity = item + sites::QUANTITY;
    match image.read::<8>(quantity).map(i64::from_le_bytes) {
        Some(first) if item >= LOWEST_ADDRESS => {
            let first = first.clamp(0, sites::MOST);
            let new_first = first_stack(before.cash, first, after).ok_or(Error::Split)?;
            // SAFETY: a readable i64 field of the wallet's cash item, written on the game's
            // thread under the native lock, as the game's own booking writes it.
            unsafe { std::ptr::write_unaligned(quantity as *mut i64, new_first) };
            if image.read::<8>(quantity).map(i64::from_le_bytes) != Some(new_first) {
                return Err(Error::NotTaken);
            }
        }
        // SAFETY: as above.
        _ if after > before.cash && call.credit => unsafe {
            credit(call, image, inventory, after - before.cash)?;
            // Booked a moment later: the answer is what the wallet holds then.
            return Ok(Held {
                cash: after,
                bank: before.bank,
            });
        },
        _ => return Err(Error::NoCash),
    }
    if call.hud {
        // SAFETY: as above, with the functions of [`sites::HUD`] checked.
        unsafe { tell_hud(call) };
    }
    // SAFETY: as above.
    Ok(unsafe { held(call, inventory) })
}

/// The game's own credit of `amount` into a wallet with no cash item yet, which makes one.
///
/// # Safety
/// As [`write_cash`], with [`sites::PAY_CREDIT`] checked.
unsafe fn credit(call: &Call, image: &Image, inventory: u64, amount: i64) -> Result<(), Error> {
    let query = image
        .read_u64(inventory + sites::INVENTORY_QUERY)
        .filter(|query| *query >= LOWEST_ADDRESS)
        .ok_or(Error::NotReady)?;
    let none = image
        .read_u32(call.base + sites::NO_TRANSACTION_ID)
        .ok_or(Error::NotReady)?;
    let mut transaction = none;
    let flags = 0u8;
    // SAFETY: the caller's promise; `transaction` and `flags` live through the call.
    unsafe {
        let pay: PayCredit = call.function(sites::PAY_CREDIT.rva);
        pay(
            query,
            &raw mut transaction,
            sites::CURRENCY_CASH,
            amount,
            sites::PAY_CREDIT_REASON,
            &raw const flags,
        );
    }
    if transaction == none {
        return Err(Error::Refused);
    }
    Ok(())
}

/// The HUD, the map and the wheel told the new totals, as the game does after a booking.
///
/// # Safety
/// As [`write_cash`], with the functions of [`sites::HUD`] checked.
pub(super) unsafe fn tell_hud(call: &Call) {
    // SAFETY: the caller's promise.
    unsafe {
        let total = |rva: u64| -> i64 { call.function::<Total>(rva)() };
        let hud: HudUpdated = call.function(sites::HUD_WALLET_UPDATED.rva);
        hud(
            total(sites::ALL_TOTAL.rva),
            total(sites::CASH_TOTAL.rva),
            total(sites::STASH_TOTAL.rva),
            total(sites::BANK_TOTAL.rva),
        );
    }
}

/// Run `call` through the guard; a fault ends the game, as one inside a native does.
///
/// # Safety
/// On the game's main thread, from the frame tick; the functions it reaches checked.
unsafe fn guarded(image: &Image, mut call: Call) -> Result<Held, Error> {
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call.
    match unsafe { crate::guard::call(run, (&raw mut call).cast()) } {
        Ok(()) => call.outcome,
        Err(fault) => {
            crate::natives::fault_checked(image, None, before, fault);
            Err(Error::Faulted)
        }
    }
}

/// What a call may do beyond its own work: make the wallet's cash item with the credit, lower the
/// bank, tell the HUD.
#[derive(Clone, Copy, Default)]
pub(super) struct May {
    pub(super) credit: bool,
    pub(super) take: bool,
    pub(super) hud: bool,
}

fn call(image: &Image, what: What, total: i64, may: May) -> Call {
    Call {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        base: image.base,
        what,
        credit: may.credit,
        take: may.take,
        hud: may.hud,
        total,
        outcome: Err(Error::Unavailable),
    }
}

/// The wallet and the bank.
///
/// # Safety
/// As [`guarded`], with [`sites::READ`] and [`sites::WRITE`] checked.
pub(super) unsafe fn read(image: &Image) -> Result<Held, Error> {
    // SAFETY: the caller's promise.
    unsafe { guarded(image, call(image, What::Read, 0, May::default())) }
}

/// The wallet set to `cash`; the HUD told when `may.hud`, and the credit used for a wallet with
/// no cash item when `may.credit`.
///
/// # Safety
/// As [`guarded`], with [`sites::READ`] and [`sites::WRITE`] checked, and [`sites::PAY_CREDIT`]
/// when `may.credit`, [`sites::HUD`] when `may.hud`.
pub(super) unsafe fn set_cash(image: &Image, cash: i64, may: May) -> Result<Held, Error> {
    // SAFETY: the caller's promise.
    unsafe { guarded(image, call(image, What::SetCash, cash, may)) }
}

/// The bank set to `bank` through the game's own transactions: raised, and lowered when
/// `may.take`; the HUD told of a raise when `may.hud`.
///
/// # Safety
/// As [`guarded`], with [`sites::READ`], [`sites::WRITE`], [`sites::PAY_CREDIT`] and
/// [`sites::BANK`] checked, [`sites::BANK_TAKE`] when `may.take` and [`sites::HUD`] when
/// `may.hud`.
pub(super) unsafe fn set_bank(image: &Image, bank: i64, may: May) -> Result<Held, Error> {
    // SAFETY: the caller's promise.
    unsafe { guarded(image, call(image, What::SetBank, bank, may)) }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7e580b64:
// `mods/sixm/src/wallet.rs` (the title's functions with their entry bytes, the currency and
// bucket hashes, the credit's reason, the inventory's and the cash item's offsets, the game's
// most per bucket, and the closure `for_each` takes). FasterMP's file says of these: "The
// addresses, layouts and the order of calls follow VISE's `VISE::_ADD_CASH`
// (https://github.com/letilav0/VISE, core/src/cash.cpp), MIT." Changed by the ROME VI
// contributors, 2026: the entry checks are ROME VI's patterns (`crate::ui::code`), grouped by
// what needs them; the stash's getter is kept only for telling the HUD.

//! Where the game keeps the player's money in this build, and the title's functions that read and
//! change it. Every offset is from the title's base and holds for build 1.0.2.1 only
//! ([`crate::image::SUPPORTED_BLAKE3`]): nothing is called before its first bytes matched.
//!
//! The game keeps money as an inventory item, `CURRENCY_CASH` ([`CURRENCY_CASH`]), whose
//! quantity is an `i64` at [`QUANTITY`]; one item, or a few stacks, per bucket (a "pathset"):
//! the wallet (cash), the bank (two pathsets) and the stash.

use crate::ui::code::Code;

/// `local_inventory() -> *Inventory`: the local player's inventory.
pub const LOCAL_INVENTORY: Code = Code {
    name: "money: local inventory",
    rva: 0x02ED_E700,
    bytes: "48 8B 05 31 87 C7 07 48",
};
/// `item_definition(u32 pathset) -> *Definition`: the item definition a bucket's search takes.
pub const ITEM_DEFINITION: Code = Code {
    name: "money: item definition",
    rva: 0x0333_8D40,
    bytes: "56 48 8B 05 58 E8 87 07",
};
/// `for_each(*Inventory, *Definition, *Closure)`: calls the closure for each item of a bucket.
pub const FOR_EACH: Code = Code {
    name: "money: for each item",
    rva: 0x02EB_7360,
    bytes: "41 56 56 57 53 48 81 EC",
};
/// The closure's call that keeps the first item found.
pub const FIND_FIRST: Code = Code {
    name: "money: find first",
    rva: 0x02EB_7310,
    bytes: "56 48 83 EC 20 8B 41 08",
};
/// `quantity_sum(*Inventory, u32 item, u32 pathset) -> i64`: how much of an item a bucket holds.
pub const QUANTITY_SUM: Code = Code {
    name: "money: quantity sum",
    rva: 0x00B1_EF00,
    bytes: "56 57 53 48 81 EC A0",
};
/// The closure's copy entry.
pub const CALLBACK_COPY: Code = Code {
    name: "money: closure copy",
    rva: 0x008D_04C0,
    bytes: "48 85 C9 74 08 C5 F8 10",
};
/// The closure's destroy entry (a bare `ret`).
pub const CALLBACK_DESTROY: Code = Code {
    name: "money: closure destroy",
    rva: 0x0000_4380,
    bytes: "C3 CC CC CC",
};
/// `pay_credit(u64 query, *u32 transaction, u32 item, i64 amount, u32 reason, *const u8 flags)`:
/// the game's own credit, which makes the wallet's cash item when it has none yet.
pub const PAY_CREDIT: Code = Code {
    name: "money: pay credit",
    rva: 0x011F_C930,
    bytes: "4D 85 C9 0F 8F A7 7E CC",
};
/// A `u32` in the title's data: the transaction id that says "not booked".
pub const NO_TRANSACTION_ID: u64 = 0x0AB3_CD80;
/// `cash_total() -> i64`, `bank_total() -> i64`, `stash_total() -> i64`, `all_total() -> i64`:
/// the getters the game tells its HUD from.
pub const CASH_TOTAL: Code = Code {
    name: "money: cash total",
    rva: 0x00B7_C9E0,
    bytes: "48 83 EC 28 48 8B 05 4D",
};
pub const BANK_TOTAL: Code = Code {
    name: "money: bank total",
    rva: 0x00B7_C910,
    bytes: "48 83 EC 28 48 8B 05 1D",
};
pub const STASH_TOTAL: Code = Code {
    name: "money: stash total",
    rva: 0x00B7_C990,
    bytes: "48 83 EC 28 48 8B 05 9D",
};
pub const ALL_TOTAL: Code = Code {
    name: "money: all total",
    rva: 0x00B7_CA30,
    bytes: "48 83 EC 28 48 8B 05 FD",
};
/// `hud_wallet_updated(i64 all, i64 cash, i64 stash, i64 bank)`: the HUD, the map and the wheel
/// told the new totals, as the game does after a booking.
pub const HUD_WALLET_UPDATED: Code = Code {
    name: "money: hud updated",
    rva: 0x00B7_CA60,
    bytes: "48 83 EC 48 48 8D 44 24",
};

/// What reading the wallet and the bank needs.
pub const READ: [&Code; 2] = [&LOCAL_INVENTORY, &QUANTITY_SUM];
/// What changing the wallet's first stack needs, beyond [`READ`].
pub const WRITE: [&Code; 5] = [
    &ITEM_DEFINITION,
    &FOR_EACH,
    &FIND_FIRST,
    &CALLBACK_COPY,
    &CALLBACK_DESTROY,
];
/// What telling the HUD needs.
pub const HUD: [&Code; 5] = [
    &CASH_TOTAL,
    &BANK_TOTAL,
    &STASH_TOTAL,
    &ALL_TOTAL,
    &HUD_WALLET_UPDATED,
];

/// The money item's name hash.
pub const CURRENCY_CASH: u32 = 0x7C40_7083;
/// The buckets' pathsets: the wallet, the bank's two and the stash.
pub const PATHSET_WALLET: u32 = 0x96F2_DE61;
pub const PATHSET_BANK: u32 = 0x545A_A73A;
pub const PATHSET_BANK_SECONDARY: u32 = 0x3CC9_BCDC;
/// The reason the credit is booked under.
pub const PAY_CREDIT_REASON: u32 = 0xBC94_03C8;
/// Where the inventory keeps the query the credit takes.
pub const INVENTORY_QUERY: u64 = 0x198;
/// Where a cash item keeps its quantity (`i64`).
pub const QUANTITY: u64 = 0x18;

/// The most any bucket holds, as the game caps it.
pub const MOST: i64 = 999_999_999;

/// The closure `for_each` takes (a `rage::function`): its payload, then its call, copy and
/// destroy entries at 0x50, 0x58 and 0x60; 0x70 bytes, 16-aligned.
#[repr(C, align(16))]
pub struct FindFirst {
    /// Where the first item found is written.
    pub out_item: *mut u64,
    pub key_filter: u32,
    pub name_hash: u32,
    pub padding: [u8; FIND_PADDING],
    pub callback: u64,
    pub copy: u64,
    pub destroy: u64,
    pub tail: u64,
}

/// The closure's bytes between its payload and its entries.
pub const FIND_PADDING: usize = 0x40;
/// The closure's size and where its call entry is.
const FIND_SIZE: usize = 0x70;
const FIND_CALLBACK_AT: usize = 0x50;
const _: () = assert!(size_of::<FindFirst>() == FIND_SIZE);
const _: () = assert!(std::mem::offset_of!(FindFirst, callback) == FIND_CALLBACK_AT);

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
//
// The bank's transaction (its functions with their entry bytes, the inventory's id and storage
// offsets, the transaction's and the offered slots' layouts) is from the same file at FasterMP
// commit 439c426f, on the branch of FasterMP's pull request 1064 before it was merged (the
// bank was left out of the merge); FasterMP's file says of it: "the addresses, layouts and the
// order of calls follow VISE's `VISE::_ADD_CASH` and `VISE::_BANK_CREDIT`
// (https://github.com/letilav0/VISE, core/src/cash.cpp), MIT; its bank transaction follows
// ACDevkit's Kerosene (src/wallet.cpp), MIT".
//
// The bank's take (the remove transaction with its entry bytes, the item's id offset, the item
// walk's group layout and the most stacks taken at once) is from FasterMP commit 48e6c2d6 (its
// main branch, after its pull request 1318): `mods/sixm/src/bank.rs` (`remove`) and
// `mods/sixm/src/wallet.rs` (`each_group`, `STACKS_PER_TAKE`); FasterMP's file says the remove
// transaction is the one `_REMOVE_WEAPON_FROM_PED_BY_GUID` calls and the item id's offset is
// from VISE's notes (https://github.com/letilav0/VISE, MIT). Changed by the ROME VI
// contributors, 2026: at most 8 stacks a take, the most FasterMP saw the game take at once.

//! Where the game keeps the player's money in this build, and the title's functions that read and
//! change it. Every offset is from the title's base and holds for build 1.0.2.1 only
//! ([`crate::image::SUPPORTED_BLAKE3`]): nothing is called before its first bytes matched.
//!
//! The game keeps money as an inventory item, `CURRENCY_CASH` ([`CURRENCY_CASH`]), whose
//! quantity is an `i64` at [`QUANTITY`]; one item, or a few stacks, per bucket (a "pathset"):
//! the wallet (cash), the bank (two pathsets) and the stash.
//!
//! The bank's stacks are tiers the game fills by its own rules, and the game keeps its own books
//! of them: it takes money in only through its own bank ("BuckMe") transaction, offered slots
//! by [`BANK_FIND_SLOTS`], and gives it out only through its own remove transaction on one stack
//! ([`BANK_REMOVE`]), as it takes an item out by its id. A stack written by hand leaves the books
//! and the number apart, and the game then refuses every bank transaction until it is loaded
//! again; a bank transaction with a negative part is taken and ignored.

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

/// `inventory_ready(u32 id, u64 storage) -> u32`: nonzero when the inventory takes transactions.
pub const INVENTORY_READY: Code = Code {
    name: "money: inventory ready",
    rva: 0x0012_9270,
    bytes: "48 89 D0 48 85 D2 74 0A 89 CA 48 89",
};
/// `new_transaction(u64 query, u32 reason, u8, u32) -> *Transaction`: a bank transaction begun.
pub const BANK_NEW_TRANSACTION: Code = Code {
    name: "money: bank transaction",
    rva: 0x02EC_2410,
    bytes: "48 83 EC 28 89 D0 48 8D 54 24 27 44",
};
/// `find_slots(u64 query, u32 item, i64 amount, *SlotList, *Definition, u64) -> u8`: the bank's
/// tiers offered for an amount, each with how much it takes.
pub const BANK_FIND_SLOTS: Code = Code {
    name: "money: bank slots",
    rva: 0x008F_8C70,
    bytes: "41 57 41 56 41 54 56 57 55 53 48 81",
};
/// `make_change(*Change, u32 item, i64 part, *Slot, u32 slot id, u8, u32 reason, *Id, u64, u8)`:
/// one slot's part made into a change.
pub const BANK_MAKE_CHANGE: Code = Code {
    name: "money: bank make change",
    rva: 0x02EB_A520,
    bytes: "41 57 41 56 56 57 55 53 48 81 EC 48",
};
/// `add_change(*Transaction, *Change, u8)`: a change put in the transaction.
pub const BANK_ADD_CHANGE: Code = Code {
    name: "money: bank add change",
    rva: 0x015A_4F20,
    bytes: "41 56 56 57 53 48 81 EC 18 02 00 00",
};
/// `free_change(*Change)`: what a change holds given back.
pub const BANK_FREE_CHANGE: Code = Code {
    name: "money: bank free change",
    rva: 0x00BF_E920,
    bytes: "41 57 41 56 56 57 53 48 83 EC 20 48",
};
/// `commit(u64 query, *u32 transaction id, **Transaction)`: the transaction booked.
pub const BANK_COMMIT: Code = Code {
    name: "money: bank commit",
    rva: 0x00DA_ABA0,
    bytes: "56 57 53 48 83 EC 20 48 89 D6 49 8B",
};
/// `free(*u8)`: a slot list the game grew onto its heap given back.
pub const BANK_FREE: Code = Code {
    name: "money: bank free",
    rva: 0x04D9_C130,
    bytes: "E9 1B 00 00 00 CC CC CC CC CC CC CC",
};
/// 16 bytes in the title's data: the item id that says "no item", which a change carries.
pub const BANK_NO_ITEM_ID: u64 = 0x0ABB_6900;
/// `remove(u64 query, *u32 transaction, *const ItemId, u64 count, u32 reason)`: `count` of one
/// item taken out through a transaction, by the item's id; for money the count is dollars. The
/// function `_REMOVE_WEAPON_FROM_PED_BY_GUID` calls with a count of 1. The transaction id stays
/// [`NO_TRANSACTION_ID`]'s when the game refused it.
pub const BANK_REMOVE: Code = Code {
    name: "money: bank remove",
    rva: 0x0114_A4C0,
    bytes: "41 56 56 57 53 48 83 EC 58 48 89 CF",
};

/// What reading the wallet needs.
pub const READ: [&Code; 2] = [&LOCAL_INVENTORY, &QUANTITY_SUM];
/// What walking a bucket's items needs, beyond [`READ`]: reading the bank over its stacks and
/// changing the wallet's first stack.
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

/// What putting money in the bank needs, beyond [`READ`], [`WRITE`] and [`PAY_CREDIT`] (whose
/// check stands for [`NO_TRANSACTION_ID`] being this build's).
pub const BANK: [&Code; 8] = [
    &INVENTORY_READY,
    &BANK_NEW_TRANSACTION,
    &BANK_FIND_SLOTS,
    &BANK_MAKE_CHANGE,
    &BANK_ADD_CHANGE,
    &BANK_FREE_CHANGE,
    &BANK_COMMIT,
    &BANK_FREE,
];

/// What taking money out of the bank needs, beyond [`READ`], [`WRITE`] and [`PAY_CREDIT`].
pub const BANK_TAKE: [&Code; 1] = [&BANK_REMOVE];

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
/// Where the inventory keeps its id (`u32`) and its storage (`u64`), which
/// [`INVENTORY_READY`] takes.
pub const INVENTORY_ID: u64 = 0x0C;
pub const INVENTORY_STORAGE: u64 = 0x10;
/// Where a bank transaction keeps how many changes it holds (`u32`).
pub const TRANSACTION_CHANGES: u64 = 0x16C;
/// The entry of a transaction's table that deletes it, called `(transaction, 1)` when it holds
/// nothing to book.
pub const TRANSACTION_DELETE_ENTRY: u64 = 3;
/// The argument that entry takes: free the transaction too.
pub const TRANSACTION_DELETE_FREES: u32 = 1;
/// Where a cash item keeps its quantity (`i64`).
pub const QUANTITY: u64 = 0x18;
/// Where an item keeps its id ([`ITEM_ID_SIZE`] bytes), which [`BANK_REMOVE`] takes.
pub const ITEM_ID: u64 = 0x20;
/// What the item walk hands its closure for each group: where the group's item pointers are
/// (`u64` at [`GROUP_ITEMS`]) and how many (`u16` at [`GROUP_COUNT`]).
pub const GROUP_ITEMS: u64 = 0x08;
pub const GROUP_COUNT: u64 = 0x10;
/// The most stacks one take removes from. Hundreds of remove transactions at once made the game
/// fail in its allocator; 8 never did. A larger take goes on in the next write.
pub const STACKS_PER_TAKE: usize = 8;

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

/// One slot the bank offers: its key (two `u64`s at 0 and 8), how much it takes (`i64` at
/// [`SLOT_PART`]) and its id (`u32` at [`SLOT_ID`]); [`SLOT_SIZE`] bytes.
pub const SLOT_SIZE: usize = 0x38;
pub const SLOT_KEY_SECOND: u64 = 0x08;
pub const SLOT_PART: u64 = 0x20;
pub const SLOT_ID: u64 = 0x30;
/// How many slots the list holds in place before the game grows it onto its heap.
pub const SLOTS_IN_PLACE: usize = 4;
/// The most slots read from one offer.
pub const MOST_SLOTS: u32 = 64;

/// The slots the bank offers for an amount, as `find_slots` fills it: its room, how many, where
/// they are (its own [`SlotList::own`] until the game grows it).
#[repr(C, align(16))]
pub struct SlotList {
    pub capacity: u32,
    pub count: u32,
    pub data: *mut u8,
    pub own: [u8; SLOTS_IN_PLACE * SLOT_SIZE],
}

/// Where the slots kept in place start.
const SLOTS_OWN_AT: usize = 0x10;
const _: () = assert!(std::mem::offset_of!(SlotList, own) == SLOTS_OWN_AT);

/// The bytes one change takes, which `make_change` fills and `free_change` empties.
pub const CHANGE_SIZE: usize = 0x200;
/// One change, 16-aligned.
#[repr(C, align(16))]
pub struct Change(pub [u8; CHANGE_SIZE]);
/// An item id (16 bytes), 16-aligned.
#[repr(C, align(16))]
pub struct ItemId(pub [u8; ITEM_ID_SIZE]);
/// The bytes an item id takes.
pub const ITEM_ID_SIZE: usize = 16;

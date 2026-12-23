// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game lays out in its world for a player to take, read without calling the game: the
//! map's own objects that give an item (drugs, jewellery, cash, ammunition, guns, ...), the store
//! each stands in ([`stores`]), and its safes, lockboxes, cash registers and cash drawers
//! ([`tills`]).
//! Every read goes through [`Memory`] and is refused ([`Untrusted`]) rather than guessed.
//!
//! What this build shows (offsets from the image base, read with a disassembler and checked in
//! a dump of the running game, `docs/design/NATIVES-TRACED.md`, "What the world gives"):
//!
//! - **No spawner.** Such an item is an ordinary object of the map. The game makes it something
//!   to take when the player comes near, in one step over its interactive objects
//!   (`+0x2F7C7C0`), by its model: the model's record names the pickup it is
//!   ([`record::PICKUP`]), or the model has a loot configuration. That step does nothing with an
//!   object that is not visible (`+0x2F7C906`), so a hidden one gives nothing.
//! - **The models' records** are a sorted table `{u64 model key, u64 record}` in the object at
//!   [`RECORDS_OWNER`] (`+0x4FA4CB0`); the models with a loot configuration are one
//!   `{u64 model key, u32 configuration, u32}` in the object at [`LOOT_OWNER`] (`+0x1167D00`).
//!   Both are the game's data: the models are read from it, not listed here.
//! - **Guns** have no record. The map lays them out as fifteen stand-in models ([`GUNS`]), and an
//!   object that is a weapon has the component the game's lookup `+0x4F39FD0` finds. Whether the
//!   game keeps the stand-in's model on the object it makes is not known, so either tells a gun.
//! - **Whose an object is** stands in five bits of the word at [`field::OWNER_WORD`]
//!   (`+0x1676F23`). In the dump 3,811 of 4,013 objects have [`OWNER_MAP`] or
//!   [`OWNER_MAP_INSIDE`], all of them furniture of the map; what a script or a resource makes
//!   has 5 (`CREATE_OBJECT`, `+0x4C21AC0`), and what people carry, wear or drop has others.
//! - **Visible** is bit 0 of the byte at [`field::VISIBLE_BYTE`] (`IS_ENTITY_VISIBLE`,
//!   `+0x3C2BE39`).
//!
//! The reads are vouched for by the bytes of the game's own code that make them ([`CODES`]);
//! another build has the feature do nothing ([`supported`]).

pub mod stores;
pub mod tills;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::hooks::decode::Memory;
use crate::image::Image;
use crate::map_objects::{self, OBJECT};
use crate::pools::{self, Untrusted};
use crate::ui::code::{self, Code};
use stores::{Insides, Store};
use tills::{DRAWERS, LOCKBOXES, Money, Part, Parts, TILLS};

/// Where the image holds the pointer to the object with the models' records (`+0x2F7C9D2`:
/// `mov rcx, [rip+0x7C02C77]`).
pub const RECORDS_OWNER: u64 = 0xAB7_F650;
/// Where the image holds the pointer to the object with the loot configurations (`+0x15A2290`'s
/// lookup hands it to `+0x1167D00`).
pub const LOOT_OWNER: u64 = 0xA02_E2C8;

/// The models' records in the object at [`RECORDS_OWNER`]: the table and its u16 count.
const RECORDS_TABLE: u64 = 0x370;
const RECORDS_COUNT: u64 = 0x378;
/// The models with a loot configuration in the object at [`LOOT_OWNER`], likewise.
const LOOT_TABLE: u64 = 0x98;
const LOOT_COUNT: u64 = 0xA0;
/// Both tables' entries: 16 bytes, the model key first and the value after it.
const ENTRY: usize = 16;
const ENTRY_VALUE: usize = 8;

/// Fields of a model's record.
pub mod record {
    /// The pickup the model is (u32, 0: none; `+0x2F7D16F`).
    pub const PICKUP: u64 = 0x128;
}

/// Fields of an object.
pub mod field {
    pub const VISIBLE_BYTE: u64 = 0x34;
    pub const OWNER_WORD: u64 = 0xB4;
}

/// "Visible" in [`field::VISIBLE_BYTE`].
pub const VISIBLE_BIT: u8 = 1;
/// The owner's five bits in [`field::OWNER_WORD`] (`bextr` with `0x501`: from bit 1, five).
const OWNER_SHIFT: u32 = 1;
const OWNER_MASK: u32 = 0x1F;
/// The map's own objects: most of them, and those of its insides.
pub const OWNER_MAP: u8 = 12;
pub const OWNER_MAP_INSIDE: u8 = 15;

/// The pickups that put something of worth in a player's hands, by the game's keys. Only
/// [`LOOT_TABLE_PICKUP`]'s and [`PARACHUTE`]'s names are recovered; the others are named after
/// the models that carry them. Left out, so left in the world: food, drink, smokes and phones
/// (`0x4241F151`, `0x4F8D9A22`, `0xE1D7A559`), lost hats and balls, and two keys whose models
/// have no recovered name.
pub const PICKUPS: [u32; 9] = [
    LOOT_TABLE_PICKUP,
    DRUGS,
    CASH_AND_MEDICINE,
    PISTOL_AMMUNITION,
    SHOTGUN_AMMUNITION,
    LONG_GUN_AMMUNITION,
    ARMOUR,
    PARACHUTE,
    COLLECTIBLE_FILM,
];
/// `pickup_generic_loot_table`: jewellery, watches, gems, gold, trading cards, masks.
pub const LOOT_TABLE_PICKUP: u32 = 0x4A0D_7D15;
pub const DRUGS: u32 = 0x06F5_1662;
pub const CASH_AND_MEDICINE: u32 = 0xAEE4_21EE;
pub const PISTOL_AMMUNITION: u32 = 0x31EF_F27D;
pub const SHOTGUN_AMMUNITION: u32 = 0x0D8E_9AC7;
pub const LONG_GUN_AMMUNITION: u32 = 0x84E7_7471;
pub const ARMOUR: u32 = 0x2EE8_823B;
/// `pickup_generic_parachute`.
pub const PARACHUTE: u32 = 0x09B7_A974;
pub const COLLECTIBLE_FILM: u32 = 0x21C2_2F11;

/// The loot configurations of things to search or pick, named after their models. Left out:
/// taps and fountains to drink from, and a bag of groceries.
pub const LOOT_CONFIGURATIONS: [u32; 5] = [
    0x0629_2046, // a wallet
    0x85F8_5FE3, // a handbag
    0x804A_3681, // first aid bags
    0x7162_7429, // a boombox
    0xF1F8_6073, // cannabis plants
];

/// The models the map lays its guns, knives, grenades and golf clubs out with (`w_preset_...`,
/// and the bare `w_root_01`): 37 places in the open and 2,177 in buildings, four in five of them
/// in gun shops. Not one has a record.
pub const GUNS: [u64; 15] = [
    0xF142_503C_6B77_5AD8, // handgun_small_01
    0xEAF1_8FAF_9BCC_5A1A, // handgun_mid_01
    0x1EDB_6B23_7344_F4B2, // handgun_large_01
    0xED10_4874_7416_8C63, // smg_small_01
    0xD347_A00A_3F13_AC71, // smg_large_01
    0xF711_5110_228B_F2E5, // rifle_assault_01
    0xCF9B_2463_BA37_A1A6, // rifle_sniper_01
    0x91C7_CD33_36E1_E855, // shotgun_01
    0x5DE2_1172_D954_B5B1, // shotgun_short_01
    0x126D_ED40_6FCE_2C6B, // explosive_01
    0xBF4C_76A3_4CEA_4DC7, // explosive_02
    0x2679_B595_33B1_FB55, // explosive_03
    0x160E_0CCF_6557_CB87, // knife_01
    0xEC35_D98C_3A10_ADBC, // sports_golf_01
    0xD590_A881_A41C_A372, // w_root_01
];

/// Ammunition whose record names no pickup though its name does (`prop_am_pu_ammo_...`: `pu` is
/// on every ammunition box that has one): explosive rounds and two bags.
pub const AMMUNITION: [u64; 3] = [
    0xAE37_B2E1_2463_7E83, // o_exp_01a
    0xD071_2070_1271_61E7, // o_bag_01a
    0x13D6_28C1_09D8_AFDF, // o_bag_01b
];

/// The components of objects (`+0x4F39FD0`): how many columns the table has, its u16 index a
/// slot and column, the weapon's column, and "none" in it.
pub const OBJECT_COMPONENT_COLUMNS: u64 = 0xABB_E024;
pub const OBJECT_COMPONENT_INDICES: u64 = 0xABB_E030;
const WEAPON_COLUMN: u32 = 0x1D;
const NO_COMPONENT: u16 = 0xFFFF;

/// The game's safes, by model key (`prop_am_rob_safe_...`; the game's own scripts tell a safe by
/// these).
pub const SAFES: [u64; 8] = [
    0x422A_C5ED_6CCE_D611, // small_keypad_01a
    0x57DF_03B5_F643_BEFC, // small_keylock_01a
    0xDE55_F231_AC12_BD35, // medium_keypad_01a
    0xE0E6_E7D0_CCF3_392B, // medium_keylock_01a
    0x5D0F_C75B_2979_B549, // large_keypad_01a
    0x5B0A_420B_C93C_830C, // reinforced_small_01a
    0x2801_CE58_677F_BCA4, // reinforced_medium_01a
    0x5C5D_D3FB_E570_FFE9, // reinforced_large_01a
];
/// `joaat("empty_safe")`: the state the game's own scripts give a safe already robbed
/// (`_SET_ROBBERY_SAFE_STATE`, kept at the safe's `+0xF4`).
pub const EMPTY_SAFE: u32 = 0x11D9_C27F;
/// No state of a script's: the safe holds what the game chooses for it.
pub const GAMES_SAFE: u32 = 0;

/// The byte runs of the game's code that make the reads, checked once before the first.
pub const CODES: [Code; 15] = [
    Code {
        name: "which object is a weapon",
        rva: 0x4F3_9FE4,
        bytes: "0F AF 0D 39 40 C8 05 48 8B 05 3E 40 C8 05 83 C1 1D 0F B7 04 48",
    },
    Code {
        name: "the models' records",
        rva: 0x4FA_4CDB,
        bytes: "0F B7 96 78 03 00 00 48 8B 8E 70 03 00 00",
    },
    Code {
        name: "where the models' records are",
        rva: 0x2F7_C9D2,
        bytes: "48 8B 0D 77 2C C0 07",
    },
    Code {
        name: "a record's pickup",
        rva: 0x2F7_D16F,
        bytes: "44 8B A8 28 01 00 00",
    },
    Code {
        name: "the loot configurations",
        rva: 0x116_7D02,
        bytes: "44 0F B7 81 A0 00 00 00 4D 85 C0 74 60 4C 8B 89 98 00 00 00",
    },
    Code {
        name: "an object's owner",
        rva: 0x167_6F1E,
        bytes: "B9 01 05 00 00 C4 E2 70 F7 8F B4 00 00 00",
    },
    Code {
        name: "that a hidden object gives nothing",
        rva: 0x2F7_C906,
        bytes: "F6 47 34 01 41 B7 01 74 A1",
    },
    Code {
        name: "an object's inside",
        rva: 0x7B_A57D,
        bytes: "8B 80 A4 00 00 00 66 85 C0 78 58 8B B1 A0 00 00 00",
    },
    Code {
        name: "an inside by its doorway",
        rva: 0x7B_A5E0,
        bytes: "48 8B 15 E1 D0 69 09 C1 F8 10 25 FF FF FF 00 48 8B 4A 28",
    },
    Code {
        name: "where the insides are",
        rva: 0x4F5_7885,
        bytes: "48 8B 0D 3C FE EF 04 0F BF C6 39 41 0C",
    },
    Code {
        name: "an object's part of a robbery",
        rva: 0x1B_01E4,
        bytes: "0F AF 0D 39 DE A0 0A 48 8B 05 3E DE A0 0A 83 C1 11 0F B7 04 48",
    },
    Code {
        name: "that a part is a safe",
        rva: tills::IS_SAFE,
        bytes: "83 FA 01 0F 94 C1 81 FA 1F 2C 00 7F",
    },
    Code {
        name: "that a part is a cash register",
        rva: tills::IS_TILL,
        bytes: "83 FA 02 0F 94 C1 81 FA 1F 2C 00 7F",
    },
    Code {
        name: "the bundles in a cash register",
        rva: 0x2E0_5550,
        bytes: "8B 41 04 48 85 C0 74 24 48 C1 E0 03 45 31 C0 48 8D 14 80 31 C0 42 83 7C 01 14 02 77 05 \
                42 03 44 01 0C 49 83 C0 28",
    },
    Code {
        name: "how a cash register is given its money",
        rva: 0x2E0_55B0,
        bytes: "56 57 48 83 EC 28 80 7A 14 00 48 89 D7 48 89 CE 75 16 8B 17 44 8B 47 10",
    },
];

/// Whether this game's code reads objects as this module does (checked once; another build is
/// logged once and has the feature do nothing).
pub fn supported(image: &Image) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let missing: Vec<&str> = CODES
            .iter()
            .filter(|code| !code::matches(code, |rva, out| image.read_into(image.at(rva), out)))
            .map(|code| code.name)
            .collect();
        if !missing.is_empty() {
            tracing::warn!(
                "world loot: this game build does not have {}; world_loot and the stores' loot settings do nothing",
                missing.join(", ")
            );
        }
        missing.is_empty() && map_objects::supported(image)
    })
}

/// A table of the game's by model key: its first entry and how many it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Table {
    first: u64,
    count: usize,
}

/// The table in the object whose pointer is at `owner`; none while the game has not made it.
fn table(memory: &impl Memory, owner: u64, first: u64, count: u64) -> Option<Table> {
    let object = memory.u64(owner).filter(|object| *object != 0)?;
    let count = u16::from_le_bytes(memory.bytes::<2>(object + count)?);
    let first = memory.u64(object + first).filter(|first| *first != 0)?;
    (count != 0).then_some(Table {
        first,
        count: usize::from(count),
    })
}

/// A table's entries: the model key and the eight bytes after it.
fn entries(memory: &impl Memory, table: Table) -> Option<Vec<(u64, u64)>> {
    let mut bytes = vec![0; table.count * ENTRY];
    if !memory.read_into(table.first, &mut bytes) {
        return None;
    }
    let word = |bytes: &[u8]| u64::from_le_bytes(bytes.try_into().expect("8 bytes"));
    Some(
        bytes
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|entry| (word(&entry[..ENTRY_VALUE]), word(&entry[ENTRY_VALUE..])))
            .collect(),
    )
}

/// The models that give something, as the game's data had them when they were read, and [`GUNS`]
/// and [`AMMUNITION`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Models {
    keys: BTreeSet<u64>,
    /// The two tables they were read from.
    from: [Table; 2],
}

impl Models {
    /// How many models give something.
    pub fn count(&self) -> usize {
        self.keys.len()
    }
}

/// The two tables, for a game image at `base`; none while the game has not made both.
fn tables(memory: &impl Memory, base: u64) -> Option<[Table; 2]> {
    Some([
        table(memory, base + RECORDS_OWNER, RECORDS_TABLE, RECORDS_COUNT)?,
        table(memory, base + LOOT_OWNER, LOOT_TABLE, LOOT_COUNT)?,
    ])
}

/// The models that give something, from the game's data: `known` as it is while the game's
/// tables are the ones it was read from, else read again. None while the game has no data.
pub fn models(memory: &impl Memory, base: u64, known: Option<Models>) -> Option<Models> {
    let from = tables(memory, base)?;
    if let Some(known) = known.filter(|known| known.from == from) {
        return Some(known);
    }
    let [records, loot] = from;
    let gives = |record: u64| {
        memory
            .u32(record + record::PICKUP)
            .is_some_and(|pickup| PICKUPS.contains(&pickup))
    };
    let mut keys: BTreeSet<u64> = GUNS.into_iter().chain(AMMUNITION).collect();
    keys.extend(
        entries(memory, records)?
            .into_iter()
            .filter(|(_, record)| gives(*record))
            .map(|(model, _)| model),
    );
    keys.extend(
        entries(memory, loot)?
            .into_iter()
            // The configuration is the low half; the high half is not part of it.
            .filter(|(_, value)| LOOT_CONFIGURATIONS.contains(&(*value as u32)))
            .map(|(model, _)| model),
    );
    Some(Models { keys, from })
}

/// One of the map's objects that gives something, or a safe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub address: u64,
    /// Its own pool handle, which names its slot's generation.
    pub handle: u32,
    pub visible: bool,
    /// The store it stands in; none outside, and in every other building.
    pub store: Option<Store>,
}

/// A cash register or a cash drawer, and what is left in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Till {
    pub item: Item,
    pub money: Money,
}

/// What one look at the object pool found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub items: Vec<Item>,
    /// The safes and lockboxes that are part of a loaded robbery place: the others hold nothing.
    pub safes: Vec<Item>,
    /// Likewise the cash registers, and the locked cash drawers.
    pub registers: Vec<Till>,
    pub drawers: Vec<Till>,
    /// Objects of the same models that are not the map's (a script's, a resource's, carried or
    /// dropped), by owner: left alone, counted for the log.
    pub others: BTreeMap<u8, u32>,
}

/// Whether the object in `slot` of the pool is a weapon, by its component.
fn is_weapon(memory: &impl Memory, components: Option<(u32, u64)>, slot: u32) -> bool {
    let Some((columns, indices)) = components else {
        return false;
    };
    let cell = u64::from(slot) * u64::from(columns) + u64::from(WEAPON_COLUMN);
    memory
        .bytes::<2>(indices + cell * 2)
        .is_some_and(|index| u16::from_le_bytes(index) != NO_COMPONENT)
}

/// The objects' component table of the image at `base`: its columns and its indices; none when
/// it has no column for weapons.
fn components(memory: &impl Memory, base: u64) -> Option<(u32, u64)> {
    let columns = memory.u32(base + OBJECT_COMPONENT_COLUMNS)?;
    let indices = memory.u64(base + OBJECT_COMPONENT_INDICES)?;
    (columns > WEAPON_COLUMN && indices != 0).then_some((columns, indices))
}

/// What a model is to this feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Item,
    Safe,
    Register,
    Drawer,
    Neither,
}

/// What `model` is, when its key alone tells.
fn kind(model: u64, models: &Models) -> Option<Kind> {
    if SAFES.contains(&model) || LOCKBOXES.contains(&model) {
        Some(Kind::Safe)
    } else if TILLS.contains(&model) {
        Some(Kind::Register)
    } else if DRAWERS.contains(&model) {
        Some(Kind::Drawer)
    } else {
        models.keys.contains(&model).then_some(Kind::Item)
    }
}

impl Look {
    /// `item`, of the kind `kind`, kept where it belongs; `part` is its part of a robbery.
    fn keep(&mut self, kind: Kind, item: Item, part: Option<Part>) {
        match (kind, part) {
            (Kind::Item, _) => self.items.push(item),
            (Kind::Safe, Some(Part::Safe)) => self.safes.push(item),
            (Kind::Register, Some(Part::Till(money))) => {
                self.registers.push(Till { item, money });
            }
            (Kind::Drawer, Some(Part::Till(money))) => self.drawers.push(Till { item, money }),
            _ => {}
        }
    }
}

/// Every object of the map that gives something and every safe, cash register and cash drawer of
/// the map, from the pool table at `table` ([`map_objects::table`]) of the image at `base`.
/// Refused as a census is when the pool, or the insides', does not add up. A model is asked once
/// a look, by its first object.
pub fn look(
    memory: &impl Memory,
    base: u64,
    table: u64,
    models: &Models,
) -> Result<Look, Untrusted> {
    let components = components(memory, base);
    let parts = components.and_then(|components| Parts::of(memory, base, components));
    let mut insides = Insides::of(memory, base)?;
    let pool = pools::pool(memory, pools::slot_of(table, OBJECT))?;
    let mut look = Look::default();
    let mut kinds: BTreeMap<u64, Kind> = BTreeMap::new();
    pools::each_live(memory, &pool, OBJECT, |address, handle, entity| {
        let at = map_objects::field::ARCHETYPE as usize;
        let archetype = u64::from_le_bytes(entity[at..at + 8].try_into().expect("8 bytes"));
        let kind = *kinds.entry(archetype).or_insert_with(|| {
            let Some(model) = map_objects::model_key(memory, archetype) else {
                return Kind::Neither;
            };
            kind(model, models).unwrap_or_else(|| {
                if is_weapon(memory, components, handle & pools::SLOT_MASK) {
                    Kind::Item
                } else {
                    Kind::Neither
                }
            })
        });
        if kind == Kind::Neither {
            return true;
        }
        let at = field::OWNER_WORD as usize;
        let word = u32::from_le_bytes(entity[at..at + 4].try_into().expect("4 bytes"));
        let owner = (word >> OWNER_SHIFT & OWNER_MASK) as u8;
        if !matches!(owner, OWNER_MAP | OWNER_MAP_INSIDE) {
            *look.others.entry(owner).or_default() += 1;
            return true;
        }
        let item = Item {
            address,
            handle,
            visible: entity[field::VISIBLE_BYTE as usize] & VISIBLE_BIT != 0,
            store: insides.store_of(entity),
        };
        let part = parts
            .filter(|_| kind != Kind::Item)
            .and_then(|parts| parts.part(memory, handle));
        look.keep(kind, item, part);
        true
    })?;
    Ok(look)
}

#[cfg(test)]
#[path = "world_loot_tests.rs"]
mod tests;

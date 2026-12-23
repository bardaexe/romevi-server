// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::hooks::decode::tests::Blocks;
use crate::pools::tests::{POOLS, STRIDE, header};

const BASE: u64 = 0x1_0000_0000;
const RECORDS_AT: u64 = 0x20_0000;
const LOOT_AT: u64 = 0x21_0000;
const RECORDS_ENTRIES: u64 = 0x22_0000;
const LOOT_ENTRIES: u64 = 0x23_0000;
const FIRST_RECORD: u64 = 0x24_0000;
const RECORD_BYTES: u64 = 0x200;
const OBJECT_POOL: u64 = 0x1_2200;
const OBJECT_WORDS: u64 = 0x1_3200;
const OBJECTS: u64 = 0x70_0000;
const ARCHETYPES: u64 = 0x80_0000;
const ARCHETYPE_BYTES: u64 = 0x80;
const LIVE: u32 = 0xC000_0000;
/// What a script and a resource make their objects with.
const OWNER_SCRIPT: u8 = 5;

const NECKLACE: u64 = 0xAAAA_0000_0000_0001;
const SODA: u64 = 0xBBBB_0000_0000_0002;
const WALLET: u64 = 0xCCCC_0000_0000_0003;
const SINK: u64 = 0xDDDD_0000_0000_0004;
const SODA_PICKUP: u32 = 0x4241_F151;
const SINK_CONFIGURATION: u32 = 0xB053_C3C1;

/// The game's data: a necklace and a soda with records, a wallet and a sink with loot.
fn data() -> Blocks {
    let mut m = Blocks::default();
    m.block(BASE + RECORDS_OWNER, 8);
    m.block(BASE + LOOT_OWNER, 8);
    m.block(RECORDS_AT, 0x400);
    m.block(LOOT_AT, 0x100);
    m.block(RECORDS_ENTRIES, 0x100);
    m.block(LOOT_ENTRIES, 0x100);
    m.block(FIRST_RECORD, 2 * RECORD_BYTES as usize);
    m.put(BASE + RECORDS_OWNER, &RECORDS_AT.to_le_bytes());
    m.put(RECORDS_AT + RECORDS_TABLE, &RECORDS_ENTRIES.to_le_bytes());
    m.put(RECORDS_AT + RECORDS_COUNT, &2u16.to_le_bytes());
    m.put(BASE + LOOT_OWNER, &LOOT_AT.to_le_bytes());
    m.put(LOOT_AT + LOOT_TABLE, &LOOT_ENTRIES.to_le_bytes());
    m.put(LOOT_AT + LOOT_COUNT, &2u16.to_le_bytes());
    let records = [(NECKLACE, LOOT_TABLE_PICKUP), (SODA, SODA_PICKUP)];
    for (index, (model, pickup)) in (0u64..).zip(records) {
        let record = FIRST_RECORD + index * RECORD_BYTES;
        m.put(RECORDS_ENTRIES + index * 16, &model.to_le_bytes());
        m.put(RECORDS_ENTRIES + index * 16 + 8, &record.to_le_bytes());
        m.put(record + record::PICKUP, &pickup.to_le_bytes());
    }
    let loot = [(WALLET, LOOT_CONFIGURATIONS[0]), (SINK, SINK_CONFIGURATION)];
    for (index, (model, configuration)) in (0u64..).zip(loot) {
        m.put(LOOT_ENTRIES + index * 16, &model.to_le_bytes());
        m.put(LOOT_ENTRIES + index * 16 + 8, &configuration.to_le_bytes());
        // The rest of the entry is not zero in the game.
        m.put(LOOT_ENTRIES + index * 16 + 12, &7u32.to_le_bytes());
    }
    m
}

/// `objects` (model, owner, visible) in the first slots of an object pool.
fn world(m: &mut Blocks, objects: &[(u64, u8, bool)]) {
    m.block(POOLS, 0x100);
    m.block(ARCHETYPES, objects.len() * ARCHETYPE_BYTES as usize);
    m.put(POOLS + u64::from(OBJECT) * 8, &OBJECT_POOL.to_le_bytes());
    let used = objects.len() as u32;
    header(m, OBJECT_POOL, OBJECTS, OBJECT_WORDS, used);
    for (slot, (model, owner, visible)) in (0u32..).zip(objects) {
        let word = LIVE | 3 << 17;
        m.put(OBJECT_WORDS + u64::from(slot) * 4, &word.to_le_bytes());
        let address = OBJECTS + u64::from(slot) * STRIDE;
        let archetype = ARCHETYPES + u64::from(slot) * ARCHETYPE_BYTES;
        m.put(address + pools::field::KIND, &[OBJECT]);
        m.put(address + field::VISIBLE_BYTE, &[u8::from(*visible)]);
        m.put(
            address + pools::field::HANDLE,
            &pools::handle(OBJECT, slot, word).to_le_bytes(),
        );
        // The bits around the owner's are not zero in the game.
        let owner = 1 | u32::from(*owner) << OWNER_SHIFT | 1 << 6;
        m.put(address + field::OWNER_WORD, &owner.to_le_bytes());
        m.put(
            address + map_objects::field::ARCHETYPE,
            &archetype.to_le_bytes(),
        );
        m.put(
            archetype + map_objects::archetype::MODEL_KEY,
            &model.to_le_bytes(),
        );
    }
}

/// `models` and those that give something without the game's tables saying so.
fn with_the_guns<const N: usize>(models: [u64; N]) -> BTreeSet<u64> {
    let mut all = BTreeSet::from(models);
    all.extend(GUNS);
    all.extend(AMMUNITION);
    all
}

#[test]
fn the_models_come_from_the_game_s_data_and_food_and_taps_are_left_out() {
    let models = models(&data(), BASE, None).unwrap();
    assert_eq!(models.keys, with_the_guns([NECKLACE, WALLET]));
    assert_eq!(models.count(), 2 + GUNS.len() + AMMUNITION.len());
}

#[test]
fn models_already_read_are_kept_until_the_game_s_table_is_another() {
    let mut m = data();
    let known = models(&m, BASE, None).unwrap();
    // The same tables: not read again, whatever a record says now.
    m.put(FIRST_RECORD + record::PICKUP, &0u32.to_le_bytes());
    assert_eq!(models(&m, BASE, Some(known.clone())), Some(known.clone()));
    // A longer table: read again.
    m.put(LOOT_AT + LOOT_COUNT, &1u16.to_le_bytes());
    let again = models(&m, BASE, Some(known)).unwrap();
    assert_eq!(again.keys, with_the_guns([WALLET]));
}

#[test]
fn a_game_without_its_data_yet_gives_no_models() {
    assert_eq!(models(&Blocks::default(), BASE, None), None);
    let mut m = data();
    m.put(RECORDS_AT + RECORDS_COUNT, &0u16.to_le_bytes());
    assert_eq!(models(&m, BASE, None), None);
    let mut m = data();
    m.put(BASE + LOOT_OWNER, &0u64.to_le_bytes());
    assert_eq!(models(&m, BASE, None), None);
}

#[test]
fn only_the_map_s_own_objects_that_give_something_are_found() {
    let mut m = data();
    world(
        &mut m,
        &[
            (NECKLACE, OWNER_MAP, true),
            (NECKLACE, OWNER_MAP_INSIDE, false),
            (NECKLACE, OWNER_SCRIPT, true),
            (SODA, OWNER_MAP, true),
            (WALLET, OWNER_MAP_INSIDE, true),
            (SAFES[0], OWNER_MAP_INSIDE, true),
            (SAFES[0], OWNER_SCRIPT, true),
        ],
    );
    let models = models(&m, BASE, None).unwrap();
    let look = look(&m, BASE, POOLS, &models).unwrap();
    let found: Vec<(u64, bool)> = look
        .items
        .iter()
        .map(|item| ((item.address - OBJECTS) / STRIDE, item.visible))
        .collect();
    assert_eq!(found, [(0, true), (1, false), (4, true)]);
    assert_eq!(look.safes.len(), 1);
    assert_eq!(
        look.safes[0].handle,
        pools::handle(OBJECT, 5, LIVE | 3 << 17)
    );
    // The resource's necklace and safe are only counted.
    assert_eq!(look.others, BTreeMap::from([(OWNER_SCRIPT, 2)]));
}

#[test]
fn the_map_s_guns_are_found_by_their_stand_in_or_by_being_a_weapon() {
    const COLUMNS: u32 = 31;
    const INDICES: u64 = 0x25_0000;
    const PISTOL_MODEL: u64 = 0xEEEE_0000_0000_0005;
    let mut m = data();
    world(
        &mut m,
        &[
            (GUNS[0], OWNER_MAP_INSIDE, true),
            (PISTOL_MODEL, OWNER_MAP, true),
            (SODA, OWNER_MAP, true),
            // In somebody's hand, or dropped: `weapon_drops`' business.
            (PISTOL_MODEL, 4, true),
        ],
    );
    let models = models(&m, BASE, None).unwrap();
    // Without the component table only the stand-in is known.
    assert_eq!(look(&m, BASE, POOLS, &models).unwrap().items.len(), 1);
    m.block(BASE + OBJECT_COMPONENT_COLUMNS, 4);
    m.block(BASE + OBJECT_COMPONENT_INDICES, 8);
    m.put(BASE + OBJECT_COMPONENT_COLUMNS, &COLUMNS.to_le_bytes());
    m.put(BASE + OBJECT_COMPONENT_INDICES, &INDICES.to_le_bytes());
    m.block(INDICES, 4 * COLUMNS as usize * 2);
    for slot in 0..4u64 {
        let weapon = if slot % 2 == 1 { 0 } else { NO_COMPONENT };
        let cell = slot * u64::from(COLUMNS) + u64::from(WEAPON_COLUMN);
        m.put(INDICES + cell * 2, &weapon.to_le_bytes());
    }
    let look = look(&m, BASE, POOLS, &models).unwrap();
    let slots: Vec<u32> = look
        .items
        .iter()
        .map(|item| item.handle & pools::SLOT_MASK)
        .collect();
    assert_eq!(slots, [0, 1]);
    assert_eq!(look.others, BTreeMap::from([(4, 1)]));
}

#[test]
fn an_object_pool_that_does_not_add_up_is_refused() {
    let mut m = data();
    world(&mut m, &[(NECKLACE, OWNER_MAP, true)]);
    m.put(OBJECT_POOL + 0x10, &2u32.to_le_bytes());
    let models = models(&m, BASE, None).unwrap();
    assert_eq!(
        look(&m, BASE, POOLS, &models),
        Err(Untrusted::Count { marked: 1, used: 2 })
    );
}

#[test]
fn the_keys_are_distinct_and_the_codes_can_match() {
    assert_eq!(BTreeSet::from(PICKUPS).len(), PICKUPS.len());
    assert_eq!(BTreeSet::from(SAFES).len(), SAFES.len());
    for code in CODES {
        assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
    }
    // The load of the records' owner reaches RECORDS_OWNER.
    let load = CODES
        .iter()
        .find(|code| code.name == "where the models' records are")
        .unwrap();
    let bytes = code::runs(load.bytes)[0].1.clone();
    let relative = i32::from_le_bytes(bytes[3..7].try_into().unwrap());
    let after = load.rva + bytes.len() as u64;
    assert_eq!(after + u64::from(relative as u32), RECORDS_OWNER);
}

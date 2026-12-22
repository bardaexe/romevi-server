// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's entity pools, read without calling the game: a census of every live vehicle or ped,
//! and a vehicle's seats. Every read goes through [`Memory`] (the runtime's guarded read in the
//! game, a byte buffer in tests), takes no game lock and cannot fault; every reading checks itself
//! and is refused ([`Untrusted`]) rather than guessed when it does not add up.
//!
//! What this build shows (offsets from the image base, read with a disassembler):
//!
//! - **Pools.** [`sites::POOLS`] holds a pointer per entity type. A pool's header: the first
//!   slot at `+0x00`, the slot size (u32) at `+0x08`, the capacity (u32) at `+0x0C`, the slots in
//!   use (u32) at `+0x10`, a word per slot at `+0x28` and the live mask (u32) at `+0x30`. A slot
//!   is in use when its word has every bit of the live mask; the word's bits 17 to 26 are the
//!   slot's generation. A ped pool (the table's, to be confirmed in the game) is also at
//!   [`sites::PED_POOL`]: `_GET_NUM_FREE_SLOTS_IN_PED_POOL`
//!   (`+0x4E4BC50`) takes its capacity (`+0x0C`) and in-use count (`+0x10`) from there, and the
//!   seat reader (`+0x4DB6390`) its slots, words and live mask.
//! - **An entity** has its kind at `+0x30` (2 vehicle, 3 ped), its pose block from `+0x30`
//!   ([`crate::player::decode`]), its own pool handle at `+0x9C` (slot in bits 0 to 16, type 17 to
//!   21, generation 22 to 31) and its population type in bits 18 to 21 of the word at `+0xE8`
//!   (`GET_ENTITY_POPULATION_TYPE`'s worker, `+0x3C2FD39`).
//! - **The population types the game counts as its own population**, 2 to 5: the ones
//!   `SET_ENTITY_AS_MISSION_ENTITY` takes over from the population (`+0x1852C9A`: `bextr` of the
//!   same field, then `lea ecx, [rax-2]; cmp ecx, 4`). 0 is unknown, and the others are not the
//!   population's: [`ambient`] is false for them.
//! - **A vehicle's seats** are a component found by its handle (`+0x4EB3780`: the table at
//!   [`sites::COMPONENTS`], 0x238 bytes per entity type, a column count at `+0x14`, the column at
//!   `+0x77`, a u16 index per slot and column at `[+0x20]`, the column's store `{base, stride}` at
//!   `[+0x30] + column * 16`). The component holds the vehicle at `+0x08` (low four bits are
//!   tags), and sixteen seats from `+0x84` (`GET_PED_IN_VEHICLE_SEAT`'s worker passes
//!   `component + 0x40` to the seat reader, which reads `+0x44 + seat * 4`): seat 0 is the
//!   driver's (the script's -1). A seat holds `0x1FFFF` when empty, or the ped's handle in the
//!   ped pool: the slot in bits 0 to 16 and the generation in 17 to 26, as the slot's word has it.
//!   Some vehicles have no seat component at all.

use crate::hooks::decode::Memory;
use crate::hooks::sites;

/// Entity kinds, as the byte at `+0x30` and a handle's type bits have them.
pub const VEHICLE: u8 = 2;
pub const PED: u8 = 3;
/// An object's entry of the pool table and kind byte.
pub use super::map_objects::OBJECT;

/// Fields of an entity.
pub mod field {
    pub const KIND: u64 = 0x30;
    pub const POSE: u64 = 0x30;
    pub const HANDLE: u64 = 0x9C;
    pub const POPULATION: u64 = 0xE8;
    /// The bytes read of each entity: through the population word.
    pub const READ: usize = 0xF0;
}

/// Fields of a pool's header.
pub(crate) mod header {
    pub const BASE: usize = 0x00;
    pub const STRIDE: usize = 0x08;
    pub const CAPACITY: usize = 0x0C;
    pub const USED: usize = 0x10;
    pub const WORDS: usize = 0x28;
    pub const LIVE: usize = 0x30;
    pub const LENGTH: usize = 0x34;
}

/// The most slots a pool may have: a handle's slot is 17 bits.
pub const MAX_CAPACITY: u32 = 0x1_FFFF;
/// The largest slot this reads as plausible.
pub const MAX_STRIDE: u32 = 0x10_0000;
/// The generation bits of a slot's word.
pub(crate) const GENERATION: u32 = 0x7FE_0000;
/// An empty seat, and a handle naming nothing.
pub const NOBODY: u32 = 0x1_FFFF;
/// Seats a vehicle has room for in the game.
pub const SEATS: usize = 16;
/// A handle's slot: bits 0 to 16.
pub(crate) const SLOT_MASK: u32 = 0x1_FFFF;
/// A handle's type: the five bits from bit 17.
pub(crate) const KIND_SHIFT: u32 = 17;
pub(crate) const KIND_MASK: u32 = 0x1F;
/// How far a slot word's generation (bits 17 to 26) moves up in a handle (bits 22 to 31).
pub(crate) const GENERATION_SHIFT: u32 = 5;
/// The generation bits of a seat's ped handle: as the slot's word has them, from bit 17.
const HELD_GENERATION: u32 = 0xFFFE_0000;
/// The generation bits of an entity's handle: bits 22 to 31.
pub(crate) const HANDLE_GENERATION: u32 = 0xFFC0_0000;
/// The population type: the four bits from bit 18 of an entity's population word.
const POPULATION_SHIFT: u32 = 18;
const POPULATION_MASK: u32 = 0xF;
/// The population types that are the game's own population.
const AMBIENT_POPULATIONS: std::ops::RangeInclusive<u8> = 2..=5;
/// The low bits that are zero in a 16-byte aligned address (a pool's first slot).
const ALIGNED_16: u64 = 0xF;
/// What an entity's slot size is a multiple of.
const SLOT_ALIGNMENT: u32 = 16;
/// The low bits that are zero in a 4-byte aligned address (a pool's slot words).
const ALIGNED_4: u64 = 0x3;
/// Skipped slots a census always forgives (more, and they must be under half of the marked).
const FORGIVEN_SKIPS: u32 = 4;
/// The low bits of the seat component's vehicle pointer: tags, not address.
pub(crate) const TAG_BITS: u64 = 0xF;

/// A pool's header, as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pool {
    pub address: u64,
    pub base: u64,
    pub stride: u32,
    pub capacity: u32,
    pub used: u32,
    pub words: u64,
    pub live: u32,
}

/// Why a census, or a pool, is not trusted: nothing is done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Untrusted {
    #[error("the pool table has no pool there")]
    NoPool,
    #[error("the pool's header could not be read")]
    Unreadable,
    #[error("the pool's header is not plausible: {0}")]
    Header(&'static str),
    #[error("the pool's slot words could not be read")]
    Words,
    #[error("{marked} slots are marked in use but the pool counts {used}")]
    Count { marked: u32, used: u32 },
    #[error("{skipped} of the {marked} slots in use do not hold what they should")]
    Skipped { skipped: u32, marked: u32 },
    #[error("the pool changed while it was read")]
    Changed,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
}

/// A plausible address in the game's heap: user space above 64 KiB.
fn plausible(address: u64) -> bool {
    crate::image::HEAP.contains(&address)
}

/// The pool whose pointer is at `slot` (`sites::POOLS + kind * 8`, or [`sites::PED_POOL`]).
pub fn pool(memory: &impl Memory, slot: u64) -> Result<Pool, Untrusted> {
    let address = memory.u64(slot).ok_or(Untrusted::NoPool)?;
    if address == 0 {
        return Err(Untrusted::NoPool);
    }
    let bytes = memory
        .bytes::<{ header::LENGTH }>(address)
        .ok_or(Untrusted::Unreadable)?;
    let pool = Pool {
        address,
        base: u64_at(&bytes, header::BASE),
        stride: u32_at(&bytes, header::STRIDE),
        capacity: u32_at(&bytes, header::CAPACITY),
        used: u32_at(&bytes, header::USED),
        words: u64_at(&bytes, header::WORDS),
        live: u32_at(&bytes, header::LIVE),
    };
    let why = if !plausible(pool.base) || pool.base & ALIGNED_16 != 0 {
        Some("its first slot is not a heap address")
    } else if !pool.stride.is_multiple_of(SLOT_ALIGNMENT)
        || (pool.stride as usize) < field::READ
        || pool.stride > MAX_STRIDE
    {
        Some("its slot size is not one an entity has")
    } else if pool.capacity == 0 || pool.capacity > MAX_CAPACITY {
        Some("its capacity is out of range")
    } else if pool.used > pool.capacity {
        Some("it counts more slots in use than it has")
    } else if !plausible(pool.words) || pool.words & ALIGNED_4 != 0 {
        Some("its slot words are not at a heap address")
    } else if pool.live == 0 {
        Some("it has no live mask")
    } else {
        None
    };
    match why {
        Some(why) => Err(Untrusted::Header(why)),
        None => Ok(pool),
    }
}

/// One entity a census found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub address: u64,
    /// Its own pool handle (`+0x9C`), which names its slot's generation.
    pub handle: u32,
    pub position: [f32; 3],
    /// Its population type ([`ambient`]).
    pub population: u8,
}

impl Found {
    pub fn slot(&self) -> u32 {
        self.handle & SLOT_MASK
    }
}

/// Every live entity of one kind, as one reading of its pool.
#[derive(Clone, Debug, PartialEq)]
pub struct Census {
    pub kind: u8,
    pub pool: Pool,
    pub found: Vec<Found>,
    /// Slots marked in use, and of those the ones that did not hold a plausible entity of the
    /// kind (being made or taken apart while read, or not of the kind).
    pub marked: u32,
    pub skipped: u32,
}

impl Census {
    /// The entity at `address`, if this census found it.
    pub fn at(&self, address: u64) -> Option<&Found> {
        self.found.iter().find(|found| found.address == address)
    }

    /// The entity whose handle is `handle`, if this census found it.
    pub fn by_handle(&self, handle: u32) -> Option<&Found> {
        self.found.iter().find(|found| found.handle == handle)
    }
}

/// The handle an entity in slot `slot` of a pool of `kind` has, given the slot's word.
pub fn handle(kind: u8, slot: u32, word: u32) -> u32 {
    u32::from(kind & KIND_MASK as u8) << KIND_SHIFT
        | (slot & SLOT_MASK)
        | (word & GENERATION) << GENERATION_SHIFT
}

/// The population type in an entity's population word.
pub fn population(word: u32) -> u8 {
    ((word >> POPULATION_SHIFT) & POPULATION_MASK) as u8
}

/// Whether a population type is the game's own population (2 to 5), the ones the game itself
/// lets a script take over as population; 0 (unknown) and the others are not.
pub fn ambient(population: u8) -> bool {
    AMBIENT_POPULATIONS.contains(&population)
}

/// Read every live entity of `kind` in the pool whose pointer is at `slot`. Refused, rather than
/// partly believed, when the pool's own count does not match the slots marked in use, when the
/// count changed while it was read, or when most marked slots do not hold an entity of the kind.
pub fn census(memory: &impl Memory, slot: u64, kind: u8) -> Result<Census, Untrusted> {
    let pool = pool(memory, slot)?;
    let mut found = Vec::new();
    let (marked, skipped) = each_live(memory, &pool, kind, |address, handle, entity| {
        let pose: &[u8; crate::player::POSE_LEN] = entity
            [field::POSE as usize..field::POSE as usize + crate::player::POSE_LEN]
            .try_into()
            .expect("a pose block");
        let Some(position) = crate::player::decode(pose).map(|pose| pose.position) else {
            return false;
        };
        found.push(Found {
            address,
            handle,
            position,
            population: population(u32_at(entity, field::POPULATION as usize)),
        });
        true
    })?;
    Ok(Census {
        kind,
        pool,
        found,
        marked,
        skipped,
    })
}

/// Visit every slot of `pool` marked in use whose entity is of `kind` and holds its own handle:
/// `visit(address, handle, bytes)` with the first [`field::READ`] bytes of the entity, answering
/// whether it held what it should (false counts the slot as skipped, as is a slot that is not of
/// the kind). The slots marked in use and those skipped; refused, rather than partly believed,
/// when the pool's own count does not match the slots marked in use, when the count changed
/// while it was read, or when most marked slots do not hold an entity of the kind.
pub fn each_live(
    memory: &impl Memory,
    pool: &Pool,
    kind: u8,
    mut visit: impl FnMut(u64, u32, &[u8; field::READ]) -> bool,
) -> Result<(u32, u32), Untrusted> {
    let mut words = vec![0u8; pool.capacity as usize * 4];
    if !memory.read_into(pool.words, &mut words) {
        return Err(Untrusted::Words);
    }
    let (mut marked, mut skipped) = (0u32, 0u32);
    let mut entity = [0u8; field::READ];
    for (index, word) in words.as_chunks::<4>().0.iter().enumerate() {
        let word = u32::from_le_bytes(*word);
        if word & pool.live != pool.live {
            continue;
        }
        marked += 1;
        let slot = index as u32;
        let address = pool.base + u64::from(slot) * u64::from(pool.stride);
        let read = memory.read_into(address, &mut entity);
        let kept = read
            && entity[field::KIND as usize] == kind
            && u32_at(&entity, field::HANDLE as usize) == handle(kind, slot, word)
            && visit(address, handle(kind, slot, word), &entity);
        if !kept {
            skipped += 1;
        }
    }
    // The pool's own count, again: a pool that changed while read is read again next time.
    let used = memory
        .u32(pool.address + header::USED as u64)
        .ok_or(Untrusted::Unreadable)?;
    if used != pool.used {
        return Err(Untrusted::Changed);
    }
    if marked != pool.used {
        return Err(Untrusted::Count {
            marked,
            used: pool.used,
        });
    }
    if skipped > FORGIVEN_SKIPS && skipped * 2 > marked {
        return Err(Untrusted::Skipped { skipped, marked });
    }
    Ok((marked, skipped))
}

/// The table of components by entity type, and the fields this reads.
pub mod component {
    pub const TYPE_BLOCK: u64 = 0x238;
    pub const COLUMNS: u64 = 0x14;
    pub const INDICES: u64 = 0x20;
    pub const STORES: u64 = 0x30;
    pub const SEAT_COLUMN: u64 = 0x77;
    /// The byte naming the column of a vehicle's look component (its plate text,
    /// `crate::entities::number_plate`): read by the game's lookup `+0x4E681D0` at `+0x4E681F4`
    /// (`44 0F B6 42 78`, `movzx r8d, byte [rdx+0x78]`).
    pub const LOOK_COLUMN: u64 = 0x78;
    /// A column's store: its base, then its stride at `STORE_STRIDE`.
    pub const STORE_BYTES: u64 = 16;
    pub const STORE_STRIDE: u64 = 8;
    /// A column the entity type does not have, and a slot without a component in it.
    pub const NO_COLUMN: u8 = 0xFF;
    pub const NO_INDEX: u16 = 0xFFFF;
    /// In the seat component: the vehicle, and the first seat.
    pub const VEHICLE: u64 = 0x08;
    pub const SEATS: u64 = 0x84;
}

/// The seat component of the entity whose handle is `handle`, as the game's own lookup
/// (`+0x4EB3780`) finds it in the table at `table` ([`sites::COMPONENTS`]); `None` when the
/// entity's type has no seats or the entity has none.
pub fn seat_component(memory: &impl Memory, table: u64, handle: u32) -> Option<u64> {
    self::component(memory, table, handle, component::SEAT_COLUMN)
}

/// The component of the entity whose handle is `handle` in the column named by the byte at
/// `column` of its type's block ([`component::SEAT_COLUMN`], [`component::LOOK_COLUMN`]), as the
/// game's lookups find it in the table at `table` ([`sites::COMPONENTS`]); `None` when the
/// entity's type has no such column or the entity has no such component.
pub fn component(memory: &impl Memory, table: u64, handle: u32, column: u64) -> Option<u64> {
    let block = table + u64::from((handle >> KIND_SHIFT) & KIND_MASK) * component::TYPE_BLOCK;
    let columns = memory.u32(block + component::COLUMNS)?;
    if columns == 0 {
        return None;
    }
    let column = memory.u8(block + column)?;
    if column == component::NO_COLUMN {
        return None;
    }
    let indices = memory.u64(block + component::INDICES)?;
    let cell = u64::from(handle & SLOT_MASK) * u64::from(columns) + u64::from(column);
    let index = u16::from_le_bytes(memory.bytes::<2>(indices + cell * 2)?);
    if index == component::NO_INDEX {
        return None;
    }
    let store = memory.u64(block + component::STORES)? + u64::from(column) * component::STORE_BYTES;
    let base = memory.u64(store)?;
    let stride = memory.u64(store + component::STORE_STRIDE)?;
    Some(base.wrapping_add(u64::from(index).wrapping_mul(stride)))
}

/// A vehicle's seats, as read from its seat component: `None` when it has none, or when what
/// was found does not name the vehicle back (so it is not its seat component).
pub fn seats(memory: &impl Memory, table: u64, vehicle: &Found) -> Option<[u32; SEATS]> {
    let component = seat_component(memory, table, vehicle.handle)?;
    if memory.u64(component + component::VEHICLE)? & !TAG_BITS != vehicle.address {
        return None;
    }
    let bytes = memory.bytes::<{ SEATS * 4 }>(component + component::SEATS)?;
    let mut seats = [NOBODY; SEATS];
    for (seat, held) in seats.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *seat = u32::from_le_bytes(*held);
    }
    Some(seats)
}

/// The ped a seat holds, by its address, through the ped pool (as the game's seat reader,
/// `+0x4DB6390`, resolves it): `None` for an empty seat or one whose ped is gone.
pub fn seated(memory: &impl Memory, peds: &Pool, held: u32) -> Option<u64> {
    if held == NOBODY {
        return None;
    }
    let slot = held & SLOT_MASK;
    if slot >= peds.capacity {
        return None;
    }
    let word = memory.u32(peds.words + u64::from(slot) * 4)?;
    (word & peds.live == peds.live && word & GENERATION == held & HELD_GENERATION)
        .then(|| peds.base + u64::from(slot) * u64::from(peds.stride))
}

/// The pool table's slot for `kind`.
pub fn slot_of(pools: u64, kind: u8) -> u64 {
    pools + u64::from(kind) * 8
}

/// The places this reads in the game, from the image base.
pub fn places(base: u64) -> (u64, u64, u64) {
    (
        base + sites::POOLS,
        base + sites::PED_POOL,
        base + sites::COMPONENTS,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    pub(crate) const POOLS: u64 = 0x1_1000;
    pub(crate) const PED_SLOT: u64 = 0x1_1100;
    pub(crate) const COMPONENTS: u64 = 0x10_0000;
    const VEHICLE_POOL: u64 = 0x1_2000;
    const PED_POOL: u64 = 0x1_2100;
    const VEHICLE_WORDS: u64 = 0x1_3000;
    const PED_WORDS: u64 = 0x1_3100;
    pub(crate) const VEHICLES: u64 = 0x40_0000;
    pub(crate) const PEDS: u64 = 0x50_0000;
    pub(crate) const STRIDE: u64 = 0x400;
    const LIVE: u32 = 0xC000_0000;
    const CAPACITY: u32 = 8;
    const SEAT_STORE: u64 = 0x60_0000;
    const SEAT_INDICES: u64 = 0x61_0000;
    const SEAT_STORES: u64 = 0x62_0000;

    /// A pool header at `pool` for `CAPACITY` slots at `entities`, words at `words`.
    pub(crate) fn header(m: &mut Blocks, pool: u64, entities: u64, words: u64, used: u32) {
        m.block(pool, 0x40);
        m.put(pool, &entities.to_le_bytes());
        m.put(pool + 0x08, &(STRIDE as u32).to_le_bytes());
        m.put(pool + 0x0C, &CAPACITY.to_le_bytes());
        m.put(pool + 0x10, &used.to_le_bytes());
        m.put(pool + 0x28, &words.to_le_bytes());
        m.put(pool + 0x30, &LIVE.to_le_bytes());
        m.block(words, CAPACITY as usize * 4);
        m.block(entities, CAPACITY as usize * STRIDE as usize);
    }

    /// Put a live entity of `kind` in `slot`, generation `generation`, at `at`, population
    /// type `population`.
    pub(crate) fn live(
        m: &mut Blocks,
        kind: u8,
        slot: u32,
        generation: u32,
        at: [f32; 3],
        population: u8,
    ) -> u64 {
        let (words, entities) = match kind {
            VEHICLE => (VEHICLE_WORDS, VEHICLES),
            _ => (PED_WORDS, PEDS),
        };
        let word = LIVE | generation << 17;
        m.put(words + u64::from(slot) * 4, &word.to_le_bytes());
        let address = entities + u64::from(slot) * STRIDE;
        m.put(address + 0x30, &[kind]);
        // A pose: facing +x, at `at` (no 32 m sectors).
        m.put(address + 0x30 + 32, &1.0f32.to_le_bytes());
        for (i, v) in at.iter().enumerate() {
            m.put(address + 0x30 + 64 + 4 * i as u64, &v.to_le_bytes());
        }
        m.put(address + 0x9C, &handle(kind, slot, word).to_le_bytes());
        m.put(
            address + 0xE8,
            &(u32::from(population) << 18 | 0x3).to_le_bytes(),
        );
        address
    }

    /// Two pools: vehicles (slots 1 and 4 live) and peds (slots 0, 2 and 3 live); the ped pool's
    /// pointer is also at `PED_SLOT`. Vehicle 1 has a seat component with its driver (ped 2)
    /// and a passenger (ped 3) in seat 2.
    pub(crate) fn world() -> Blocks {
        let mut m = Blocks::default();
        m.block(POOLS, 0x100);
        m.block(PED_SLOT, 8);
        m.put(POOLS + 2 * 8, &VEHICLE_POOL.to_le_bytes());
        m.put(POOLS + 3 * 8, &PED_POOL.to_le_bytes());
        m.put(PED_SLOT, &PED_POOL.to_le_bytes());
        header(&mut m, VEHICLE_POOL, VEHICLES, VEHICLE_WORDS, 2);
        header(&mut m, PED_POOL, PEDS, PED_WORDS, 3);
        let car = live(&mut m, VEHICLE, 1, 5, [10.0, 0.0, 1.0], 5);
        live(&mut m, VEHICLE, 4, 1, [200.0, 0.0, 1.0], 2);
        live(&mut m, PED, 0, 1, [0.0, 0.0, 1.0], 7);
        live(&mut m, PED, 2, 9, [10.0, 0.0, 1.0], 5);
        live(&mut m, PED, 3, 2, [10.0, 0.0, 1.0], 5);
        // The seat component table: vehicles (type 2) have 3 columns, seats in column 1; the
        // car in slot 1 has seat component 0, the one in slot 4 none.
        m.block(COMPONENTS, 0x238 * 4);
        let block = COMPONENTS + 2 * 0x238;
        m.put(block + 0x14, &3u32.to_le_bytes());
        m.put(block + 0x77, &[1]);
        m.put(block + 0x20, &SEAT_INDICES.to_le_bytes());
        m.put(block + 0x30, &SEAT_STORES.to_le_bytes());
        m.block(SEAT_INDICES, 8 * 3 * 2);
        for cell in 0..24u64 {
            m.put(SEAT_INDICES + cell * 2, &0xFFFFu16.to_le_bytes());
        }
        m.put(SEAT_INDICES + (3 + 1) * 2, &0u16.to_le_bytes());
        m.block(SEAT_STORES, 3 * 16);
        m.put(SEAT_STORES + 16, &SEAT_STORE.to_le_bytes());
        m.put(SEAT_STORES + 16 + 8, &0x100u64.to_le_bytes());
        m.block(SEAT_STORE, 0x100);
        m.put(SEAT_STORE + 8, &(car | 0x3).to_le_bytes());
        for seat in 0..16u64 {
            m.put(SEAT_STORE + 0x84 + seat * 4, &NOBODY.to_le_bytes());
        }
        m.put(SEAT_STORE + 0x84, &(2u32 | 9 << 17).to_le_bytes());
        m.put(SEAT_STORE + 0x84 + 3 * 4, &(3u32 | 2 << 17).to_le_bytes());
        m
    }

    #[test]
    fn a_census_finds_every_live_entity_of_its_kind() {
        let m = world();
        let vehicles = census(&m, slot_of(POOLS, VEHICLE), VEHICLE).unwrap();
        assert_eq!((vehicles.marked, vehicles.skipped), (2, 0));
        let slots: Vec<u32> = vehicles.found.iter().map(Found::slot).collect();
        assert_eq!(slots, [1, 4]);
        let car = vehicles.found[0];
        assert_eq!(car.address, VEHICLES + STRIDE);
        assert_eq!(car.handle, 2 << 17 | 1 | 5 << 22);
        assert_eq!(car.position, [10.0, 0.0, 1.0]);
        assert_eq!(car.population, 5);
        // The handle agrees with the one the damage hooks compute for the same entity.
        assert_eq!(
            crate::hooks::decode::handle_of(&m, POOLS, car.address),
            Some(car.handle)
        );
        let peds = census(&m, PED_SLOT, PED).unwrap();
        assert_eq!(peds.found.len(), 3);
        assert_eq!(peds.at(PEDS + 2 * STRIDE).map(|p| p.population), Some(5));
        assert!(ambient(5) && ambient(2) && !ambient(7) && !ambient(0) && !ambient(1));
    }

    #[test]
    fn a_census_that_does_not_add_up_is_refused() {
        // The pool counts one more than it marks.
        let mut m = world();
        m.put(VEHICLE_POOL + 0x10, &3u32.to_le_bytes());
        assert_eq!(
            census(&m, slot_of(POOLS, VEHICLE), VEHICLE),
            Err(Untrusted::Count { marked: 2, used: 3 })
        );
        // A slot whose entity names another handle is skipped and counted.
        let mut m = world();
        m.put(VEHICLES + 4 * STRIDE + 0x9C, &0u32.to_le_bytes());
        let vehicles = census(&m, slot_of(POOLS, VEHICLE), VEHICLE).unwrap();
        assert_eq!((vehicles.found.len(), vehicles.skipped), (1, 1));
        // A slot of another kind is skipped too.
        let mut m = world();
        m.put(VEHICLES + STRIDE + 0x30, &[3]);
        assert_eq!(
            census(&m, slot_of(POOLS, VEHICLE), VEHICLE)
                .unwrap()
                .skipped,
            1
        );
        // Implausible headers.
        for (at, bytes, why) in [
            (0x08, 0x10u32, "its slot size is not one an entity has"),
            (0x08, 0x404u32, "its slot size is not one an entity has"),
            (0x0C, 0u32, "its capacity is out of range"),
            (0x0C, 0x2_0000u32, "its capacity is out of range"),
            (0x10, 9u32, "it counts more slots in use than it has"),
            (0x30, 0u32, "it has no live mask"),
        ] {
            let mut m = world();
            m.put(VEHICLE_POOL + at, &bytes.to_le_bytes());
            assert_eq!(
                census(&m, slot_of(POOLS, VEHICLE), VEHICLE),
                Err(Untrusted::Header(why)),
                "{at:#x}"
            );
        }
        // No pool, an unreadable one, unreadable words.
        let mut m = world();
        m.put(POOLS + 2 * 8, &0u64.to_le_bytes());
        assert_eq!(
            census(&m, slot_of(POOLS, VEHICLE), VEHICLE),
            Err(Untrusted::NoPool)
        );
        m.put(POOLS + 2 * 8, &0x7777_0000u64.to_le_bytes());
        assert_eq!(
            census(&m, slot_of(POOLS, VEHICLE), VEHICLE),
            Err(Untrusted::Unreadable)
        );
        let mut m = world();
        m.put(VEHICLE_POOL + 0x28, &0x7777_0000u64.to_le_bytes());
        assert_eq!(
            census(&m, slot_of(POOLS, VEHICLE), VEHICLE),
            Err(Untrusted::Words)
        );
        // Most slots wrong: the layout is not what this reads.
        let mut m = world();
        for slot in 0..8u32 {
            live(&mut m, PED, slot, 1, [0.0; 3], 5);
            m.put(PEDS + u64::from(slot) * STRIDE + 0x30, &[9]);
        }
        m.put(PED_POOL + 0x10, &8u32.to_le_bytes());
        assert_eq!(
            census(&m, PED_SLOT, PED),
            Err(Untrusted::Skipped {
                skipped: 8,
                marked: 8
            })
        );
    }

    #[test]
    fn a_vehicle_s_seats_are_read_through_its_component() {
        let m = world();
        let vehicles = census(&m, slot_of(POOLS, VEHICLE), VEHICLE).unwrap();
        let peds = pool(&m, PED_SLOT).unwrap();
        let held = seats(&m, COMPONENTS, &vehicles.found[0]).unwrap();
        assert_eq!(seated(&m, &peds, held[0]), Some(PEDS + 2 * STRIDE));
        assert_eq!(seated(&m, &peds, held[3]), Some(PEDS + 3 * STRIDE));
        assert_eq!(seated(&m, &peds, held[1]), None);
        // The second car has no seat component.
        assert_eq!(seats(&m, COMPONENTS, &vehicles.found[1]), None);
        // A component that does not name the vehicle back is not its own.
        let mut other = vehicles.found[0];
        other.address += 0x10;
        assert_eq!(seats(&m, COMPONENTS, &other), None);
        // A seat whose ped's slot moved on to another generation names nobody.
        let mut m = world();
        m.put(PED_WORDS + 2 * 4, &(LIVE | 10 << 17).to_le_bytes());
        assert_eq!(seated(&m, &peds, held[0]), None);
    }
}

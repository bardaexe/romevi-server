// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which of the game's stores an object stands in, from the game's own data: the inside the
//! object belongs to, and that inside's model.
//!
//! - **An object's inside** is a slot of the insides' pool ([`INTERIORS`], a pool like the
//!   entities'). `GET_INTERIOR_FROM_ENTITY`'s worker (`+0x7BA550`) reads it: with the low half of
//!   the word at [`BY_DOORWAY`] negative, the high half is the slot; else the low half of the
//!   word at [`BY_ROOM`] is, negative for an object outside.
//! - **What an inside is** says the 64-bit key of its model, at [`MODEL_KEY`]. In a dump of the
//!   running game all 534 objects inside the prison lead to the prison's key this way.
//! - **Which insides are stores** says the game's name of the model, which carries the kind of
//!   place (`dn09_gun_1_gf`): `stores.txt` lists them.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use crate::hooks::decode::Memory;
use crate::pools::{self, Pool, Untrusted};

/// Where the image holds the pointer to the pool of insides (`+0x7BA5B2`, `+0x4F57885`).
pub const INTERIORS: u64 = 0x9E5_76C8;
/// An object's inside when it stands in a doorway: the low half negative, the high half the slot.
pub const BY_DOORWAY: usize = 0xA4;
/// Its room else: the inside's slot in the low half.
pub const BY_ROOM: usize = 0xA0;
/// An inside's model key.
pub const MODEL_KEY: u64 = 0x110;
const HALF_BITS: u32 = 16;

/// A kind of store whose goods have a setting of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Store {
    Gun,
    Jewelry,
    /// Every other shop: pawn, clothing, shoe, electronics, hardware, convenience, liquor and
    /// drug stores, gas stations, delis, malls and tattoo parlors.
    Shop,
}

const LIST: &str = include_str!("stores.txt");
const COMMENT: char = '#';

/// The stores' insides by model key.
static STORES: LazyLock<BTreeMap<u64, Store>> = LazyLock::new(|| parse(LIST).unwrap_or_default());

/// The list's lines, `<key> <kind> <name>`; none when one is not that.
fn parse(list: &str) -> Option<BTreeMap<u64, Store>> {
    list.lines()
        .filter(|line| !line.is_empty() && !line.starts_with(COMMENT))
        .map(|line| {
            let mut words = line.split(' ');
            let key = u64::from_str_radix(words.next()?, 16).ok()?;
            let store = match words.next()? {
                "gun" => Store::Gun,
                "jewelry" => Store::Jewelry,
                "shop" => Store::Shop,
                _ => return None,
            };
            Some((key, store))
        })
        .collect()
}

/// The store whose inside has the model `key`.
pub fn store(key: u64) -> Option<Store> {
    STORES.get(&key).copied()
}

/// The slot of the inside an object stands in, from the bytes of the object; none outside.
fn inside(entity: &[u8; pools::field::READ]) -> Option<u32> {
    let word = |at: usize| u32::from_le_bytes(entity[at..at + 4].try_into().expect("4 bytes"));
    let doorway = word(BY_DOORWAY);
    if (doorway as i16) < 0 {
        return Some(doorway >> HALF_BITS);
    }
    u32::try_from(word(BY_ROOM) as i16).ok()
}

/// The insides as one look reads them, each asked once.
pub(super) struct Insides<'m, M: Memory> {
    memory: &'m M,
    pool: Pool,
    known: BTreeMap<u32, Option<Store>>,
}

impl<'m, M: Memory> Insides<'m, M> {
    /// The pool of insides of the image at `base`, refused when it does not add up.
    pub(super) fn of(memory: &'m M, base: u64) -> Result<Self, Untrusted> {
        Ok(Self {
            memory,
            pool: pools::pool(memory, base + INTERIORS)?,
            known: BTreeMap::new(),
        })
    }

    /// The store the object with these bytes stands in, if it is one's.
    pub(super) fn store_of(&mut self, entity: &[u8; pools::field::READ]) -> Option<Store> {
        let slot = inside(entity)?;
        let (memory, pool) = (self.memory, &self.pool);
        *self.known.entry(slot).or_insert_with(|| {
            let live = slot < pool.capacity
                && memory.u32(pool.words + u64::from(slot) * 4)? & pool.live == pool.live;
            let address = pool.base + u64::from(slot) * u64::from(pool.stride);
            live.then(|| memory.u64(address + MODEL_KEY))
                .flatten()
                .and_then(store)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_each_store_s_inside_once() {
        let listed = LIST
            .lines()
            .filter(|line| !line.starts_with(COMMENT))
            .count();
        let stores = parse(LIST).unwrap();
        assert_eq!(stores.len(), listed);
        let of = |kind: Store| stores.values().filter(|store| **store == kind).count();
        assert_eq!(
            [Store::Gun, Store::Jewelry, Store::Shop].map(of),
            [26, 28, 209]
        );
        // `dn09_gun_1_gf`, `sb03_jwl_1_gfa`, `int_clt_1_gfa`, and the prison.
        assert_eq!(store(0x9ABE_687F_2FAA_8F24), Some(Store::Gun));
        assert_eq!(store(0x8E4F_F44C_1805_BBBE), Some(Store::Jewelry));
        assert_eq!(store(0x94B5_B557_839B_B84A), Some(Store::Shop));
        assert_eq!(store(0xE5AE_1B67_D4F0_9BA8), None);
    }

    #[test]
    fn an_object_s_inside_is_its_doorway_s_or_its_room_s() {
        let entity = |doorway: u32, room: u32| {
            let mut bytes = [0; pools::field::READ];
            bytes[BY_DOORWAY..BY_DOORWAY + 4].copy_from_slice(&doorway.to_le_bytes());
            bytes[BY_ROOM..BY_ROOM + 4].copy_from_slice(&room.to_le_bytes());
            bytes
        };
        assert_eq!(inside(&entity(0x0007_8001, 0xFFFF_FFFF)), Some(7));
        assert_eq!(inside(&entity(0, 0x0003_0009)), Some(9));
        assert_eq!(inside(&entity(0, 0xFFFF_FFFF)), None);
    }

    #[test]
    fn a_line_that_is_none_refuses_the_list() {
        assert_eq!(parse("9abe687f2faa8f24 bakery x"), None);
        assert_eq!(parse("not_a_key gun x"), None);
    }
}

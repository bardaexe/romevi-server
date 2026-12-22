// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapons people leave behind: while [`keep`] is on, nobody in this game drops one by dying,
//! by being knocked out or by having it shot out of their hand.
//!
//! The game asks one function, [`MAY_DROP`] (`ped handle -> bool`), before a ped's weapons fall:
//! when the ped goes down ([`REQUEST`], which only notes the drop), when the noted drop is
//! carried out ([`CARRY_OUT`]) and inside the drop itself ([`DROP`]), which goes through every
//! weapon the ped has, in hand and holstered. It says no for a ped whose config keeps its weapons
//! and for the script native `SET_PED_DROPS_WEAPONS_WHEN_DEAD`, whose flags are reasons *not* to
//! drop: 1 dead, 4 knocked out, 2 shot out of the hand. All three calls are replaced and answer
//! no while the weapons are kept. The weapon shot out of the hand is a call of its own
//! ([`KNOCKED_FROM_HAND`]), which is then not made.
//!
//! The function decides for every ped of this game: the street's, a resource's, the story's, the
//! player and the other players' stand-ins, whoever simulates them. A script that drops a weapon
//! on purpose (`MAKE_PED_DROP_WEAPON`, `_MAKE_PED_DROP_WEAPON_BY_GUID`) and pickups made by a
//! resource do not ask it. Nothing is written to a ped, so nothing has to be given back.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::image::Image;

/// Whether a ped's weapons may fall, and the drop of the weapon shot out of a hand.
pub const MAY_DROP: u64 = 0x1A4_C6C0;
pub const KNOCK_FROM_HAND: u64 = 0x5BB_2250;
/// The three calls to [`MAY_DROP`].
pub const REQUEST: u64 = 0x14F_D3BE;
pub const DROP: u64 = 0x1A4_BFDC;
pub const CARRY_OUT: u64 = 0x43C_185E;
/// The one call to [`KNOCK_FROM_HAND`].
pub const KNOCKED_FROM_HAND: u64 = 0x252_36E1;

/// The first bytes of both functions.
const MAY_DROP_BYTES: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x05, 0xFA, 0x1B, 0x5E, 0x08, 0x89, 0xCF,
];
const KNOCK_BYTES: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xD0, 0x01, 0x00, 0x00, 0xC5, 0xF8,
];
/// The calls' own bytes.
const REQUEST_BYTES: [u8; 5] = [0xE8, 0xFD, 0xF2, 0x54, 0x00];
const DROP_BYTES: [u8; 5] = [0xE8, 0xDF, 0x06, 0x00, 0x00];
const CARRY_OUT_BYTES: [u8; 5] = [0xE8, 0x5D, 0xAE, 0x68, 0xFD];
const KNOCKED_BYTES: [u8; 5] = [0xE8, 0x6A, 0xEB, 0x68, 0x03];

/// Everything compared before a call is replaced.
const EXPECTED: [(u64, &[u8]); 6] = [
    (MAY_DROP, &MAY_DROP_BYTES),
    (KNOCK_FROM_HAND, &KNOCK_BYTES),
    (REQUEST, &REQUEST_BYTES),
    (DROP, &DROP_BYTES),
    (CARRY_OUT, &CARRY_OUT_BYTES),
    (KNOCKED_FROM_HAND, &KNOCKED_BYTES),
];

type MayDrop = unsafe extern "C" fn(u64) -> u64;
type Knock = unsafe extern "C" fn(u64, u64, u64, u64);

static MAY_DROP_AT: AtomicU64 = AtomicU64::new(0);
static KNOCK_AT: AtomicU64 = AtomicU64::new(0);
/// Nobody drops a weapon now.
static KEEP: AtomicBool = AtomicBool::new(false);

/// Why the weapons cannot be kept, or not in every case.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("this game build is not known")]
    NotThisBuild,
    /// The runtime's code, and how many of the four calls were replaced before it.
    #[error("the runtime answered {code} after {replaced} of 4 calls")]
    Runtime { code: i32, replaced: usize },
}

/// Whether nobody drops a weapon from now on. Off: as the game has it.
pub fn keep(on: bool) {
    KEEP.store(on, Ordering::Release);
}

/// What the three calls reach instead of [`MAY_DROP`].
unsafe extern "C" fn may_drop(ped: u64) -> u64 {
    if KEEP.load(Ordering::Acquire) {
        return 0;
    }
    let game = MAY_DROP_AT.load(Ordering::Acquire);
    // SAFETY: set to the game's function before a call was replaced; it gets the caller's own
    // argument.
    unsafe {
        let game: MayDrop = std::mem::transmute(game as usize);
        game(ped)
    }
}

/// What the call at [`KNOCKED_FROM_HAND`] reaches instead of [`KNOCK_FROM_HAND`].
unsafe extern "C" fn knock_from_hand(ped: u64, weapon: u64, object: u64, impulse: u64) {
    if KEEP.load(Ordering::Acquire) {
        return;
    }
    let game = KNOCK_AT.load(Ordering::Acquire);
    // SAFETY: as in `may_drop`.
    unsafe {
        let game: Knock = std::mem::transmute(game as usize);
        game(ped, weapon, object, impulse);
    }
}

/// Whether the bytes `read` gives are this build's at every place.
fn known(read: impl Fn(u64, usize) -> Option<Vec<u8>>) -> bool {
    EXPECTED
        .iter()
        .all(|(at, bytes)| read(*at, bytes.len()).is_some_and(|found| found == *bytes))
}

/// Replace the four calls. Only while the runtime is attaching the framework; once. Nothing is
/// replaced unless every byte is this build's, and every drop goes on until [`keep`].
pub fn install(image: &Image) -> Result<(), Refused> {
    let read = |offset: u64, length: usize| {
        let mut bytes = vec![0; length];
        image
            .read_into(image.at(offset), &mut bytes)
            .then_some(bytes)
    };
    if !known(read) {
        return Err(Refused::NotThisBuild);
    }
    MAY_DROP_AT.store(image.at(MAY_DROP), Ordering::Release);
    KNOCK_AT.store(image.at(KNOCK_FROM_HAND), Ordering::Release);
    let host = image.host();
    let asks = may_drop as *const () as u64;
    let knocks = knock_from_hand as *const () as u64;
    let calls = [
        (REQUEST, MAY_DROP, asks),
        (DROP, MAY_DROP, asks),
        (CARRY_OUT, MAY_DROP, asks),
        (KNOCKED_FROM_HAND, KNOCK_FROM_HAND, knocks),
    ];
    for (replaced, (site, target, replacement)) in calls.into_iter().enumerate() {
        // SAFETY: the runtime checks the call at the site goes to the target; each replacement
        // takes its target's arguments and gives its result, or "no" (nothing for the knock,
        // whose caller reads no result).
        let code = unsafe { (host.replace)(image.at(site), image.at(target), replacement) };
        if code != 0 {
            return Err(Refused::Runtime { code, replaced });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_call_goes_to_its_function() {
        for (site, bytes, target) in [
            (REQUEST, REQUEST_BYTES, MAY_DROP),
            (DROP, DROP_BYTES, MAY_DROP),
            (CARRY_OUT, CARRY_OUT_BYTES, MAY_DROP),
            (KNOCKED_FROM_HAND, KNOCKED_BYTES, KNOCK_FROM_HAND),
        ] {
            assert_eq!(bytes[0], 0xE8);
            let rel = i32::from_le_bytes(bytes[1..].try_into().unwrap());
            let after = site + bytes.len() as u64;
            assert_eq!(after.wrapping_add_signed(i64::from(rel)), target);
            assert!(after < crate::image::MIN_IMAGE_SIZE);
        }
    }

    #[test]
    fn one_different_byte_anywhere_is_another_build() {
        let bytes_at = |wrong: Option<(u64, usize)>| {
            move |at: u64, _: usize| {
                let (_, bytes) = EXPECTED.iter().find(|(place, _)| *place == at)?;
                let mut bytes = bytes.to_vec();
                if let Some((_, index)) = wrong.filter(|(place, _)| *place == at) {
                    bytes[index] ^= 1;
                }
                Some(bytes)
            }
        };
        assert!(known(bytes_at(None)));
        for (place, bytes) in EXPECTED {
            for index in 0..bytes.len() {
                assert!(!known(bytes_at(Some((place, index)))), "{place:#x}+{index}");
            }
        }
    }

    /// The game's functions, made up: a ped of an even handle may drop, and each weapon shot
    /// out of a hand is counted.
    static KNOCKS: AtomicU64 = AtomicU64::new(0);
    unsafe extern "C" fn even(ped: u64) -> u64 {
        u64::from(ped.is_multiple_of(2))
    }
    unsafe extern "C" fn count(_: u64, _: u64, _: u64, _: u64) {
        KNOCKS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn nobody_drops_while_kept_and_the_game_decides_otherwise() {
        MAY_DROP_AT.store(even as *const () as u64, Ordering::Release);
        KNOCK_AT.store(count as *const () as u64, Ordering::Release);
        // SAFETY: both go to the made-up functions above.
        let asked = || unsafe {
            knock_from_hand(1, 2, 3, 4);
            [may_drop(2), may_drop(3)]
        };
        assert_eq!(asked(), [1, 0]);
        keep(true);
        assert_eq!(asked(), [0, 0]);
        keep(false);
        assert_eq!(asked(), [1, 0]);
        assert_eq!(KNOCKS.load(Ordering::Relaxed), 2);
    }
}

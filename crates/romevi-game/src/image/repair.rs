// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Repairs of the game's own bugs that a resource's native call can reach.
//!
//! **`GET_CLOSEST_VEHICLE`.** Its filter (`+0x4AAD3A0`, called for each vehicle the search finds)
//! looks up the vehicle's seat component (`call +0x4EB3780` at [`CLOSEST_VEHICLE_SEATS`]) and
//! reads `[component + 8]` at `+0x4AAD563` without checking the lookup found one. A vehicle
//! without a seat component (some have none) faults there, holding the game's native lock. The
//! call is replaced: when the lookup finds nothing, the filter is given a blank component whose
//! vehicle is a blank entity of no kind, which the seat count (`+0x4DB6280`: kind byte at `+0x30`
//! 0, so `+0x4DB6310` and `+0x562160` both give nothing) reads as no seats. The loop over the
//! seats then does not run, and the filter judges the vehicle by its own fields
//! (`+0x4AAD5FE`), as it does one whose seats are all empty. Installed whether or not the game
//! hooks are on.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::image::Image;

/// The filter's call to the seat component lookup, and the lookup.
pub const CLOSEST_VEHICLE_SEATS: u64 = 0x4AA_D519;
pub const SEAT_LOOKUP: u64 = 0x4EB_3780;

/// The blank component's and entity's size, in u64 words.
const BLANK_WORDS: usize = 64;
/// The word of the blank component that holds its vehicle (`+8`).
const COMPONENT_VEHICLE_WORD: usize = 1;

/// The blank component and entity: zeroed, 16-byte aligned, never written.
#[repr(C, align(16))]
struct Blank([u64; BLANK_WORDS]);

static BLANKS: OnceLock<(Box<Blank>, Box<Blank>)> = OnceLock::new();
static BLANK: AtomicU64 = AtomicU64::new(0);
static LOOKUP: AtomicU64 = AtomicU64::new(0);

/// What the filter's call reaches instead of the lookup: the lookup's component, or the blank one.
extern "C" fn seat_component(handle: u32) -> u64 {
    let lookup = LOOKUP.load(Ordering::Acquire);
    // SAFETY: set to the game's lookup (`fn(u32) -> u64`) before the call was replaced.
    let found = unsafe {
        let lookup: extern "C" fn(u32) -> u64 = std::mem::transmute(lookup as usize);
        lookup(handle)
    };
    if found != 0 {
        found
    } else {
        BLANK.load(Ordering::Acquire)
    }
}

/// Replace the filter's call. Only while the runtime is attaching the framework; once.
/// Returns the runtime's code (0: replaced).
pub fn install(image: &Image) -> i32 {
    let (component, _) = BLANKS.get_or_init(|| {
        let entity = Box::new(Blank([0; BLANK_WORDS]));
        // The component's vehicle (`+8`) is the blank entity. Neither is written by the game:
        // with no seats, the filter reads the component's `+8` and the entity's kind, handle
        // and `+0x20`, nothing more.
        let mut component = Box::new(Blank([0; BLANK_WORDS]));
        component.0[COMPONENT_VEHICLE_WORD] = &raw const *entity as u64;
        (component, entity)
    });
    LOOKUP.store(image.at(SEAT_LOOKUP), Ordering::Release);
    BLANK.store(&raw const **component as u64, Ordering::Release);
    let host = image.host();
    // SAFETY: the runtime checks the call at the site goes to the lookup; the replacement takes
    // the lookup's argument and gives its result, or the blank component where it gives none.
    unsafe {
        (host.replace)(
            image.at(CLOSEST_VEHICLE_SEATS),
            image.at(SEAT_LOOKUP),
            seat_component as *const () as u64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sites_are_inside_the_image() {
        for offset in [CLOSEST_VEHICLE_SEATS, SEAT_LOOKUP] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
        // `E8 rel32` at the site reaches the lookup.
        assert_eq!(CLOSEST_VEHICLE_SEATS + 5 + 0x0040_6262, SEAT_LOOKUP);
    }
}

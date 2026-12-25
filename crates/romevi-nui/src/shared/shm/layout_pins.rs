// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pins of the shared memory's layout (refactor stage S0): the game and the host each map it
//! and must agree on every byte. A change here needs a new `MAGIC`, so that a host and a game of
//! different layouts refuse each other. The size at the header's end (`limit_width`,
//! `limit_height`, for a view's memory) came without one: every field before it is where it
//! was, and memory made without it reads 0 there, the full size. So did what the overlay's host
//! asks (`cursor`, `closes`, and a slot's `state`, which was spare): only the overlay's memory
//! says anything there. And so did what a picture says of itself beyond that (`frames_wanted`,
//! `begun`, `changed`): 0 there says nothing, and is read so.

use super::{CAPACITY, HEADER, Header, MAGIC, MAX_HEIGHT, MAX_WIDTH, SIZE, SLOTS, Slot};
use std::mem::{align_of, offset_of, size_of};

#[test]
fn the_header_and_its_slots_keep_their_layout() {
    assert_eq!(MAGIC, 0x3355_4e52);
    assert_eq!(&MAGIC.to_le_bytes(), b"RNU3");
    assert_eq!(SLOTS, 3);
    assert_eq!((MAX_WIDTH, MAX_HEIGHT), (3840, 2160));
    assert_eq!(HEADER, 4096);
    assert_eq!(CAPACITY, 3840 * 2160 * 4);
    assert_eq!(SIZE, 4096 + 3 * 3840 * 2160 * 4);

    assert_eq!(size_of::<Slot>(), 24);
    assert_eq!(align_of::<Slot>(), 8);
    assert_eq!(offset_of!(Slot, width), 0);
    assert_eq!(offset_of!(Slot, height), 4);
    assert_eq!(offset_of!(Slot, visible), 8);
    assert_eq!(offset_of!(Slot, state), 12);
    assert_eq!(offset_of!(Slot, sequence), 16);

    assert_eq!(size_of::<Header>(), 152);
    assert_eq!(align_of::<Header>(), 8);
    assert_eq!(offset_of!(Header, magic), 0);
    assert_eq!(offset_of!(Header, latest), 4);
    assert_eq!(offset_of!(Header, slots), 8);
    assert_eq!(offset_of!(Header, limit_width), 80);
    assert_eq!(offset_of!(Header, limit_height), 84);
    assert_eq!(offset_of!(Header, cursor), 88);
    assert_eq!(offset_of!(Header, closes), 92);
    assert_eq!(offset_of!(Header, frames_wanted), 96);
    assert_eq!(offset_of!(Header, begun), 104);
    assert_eq!(offset_of!(Header, changed), 128);
}

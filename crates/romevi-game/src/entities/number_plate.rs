// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's number plate text, read and written in the game's memory ("plate" alone is a
//! player's name plate in this code base). No native takes or gives a plate's text.
//!
//! What this build shows (game build 1.0.2.1; offsets from the image base, read with a
//! disassembler, nothing run):
//!
//! - **The text is 8 bytes at [`TEXT`] of the vehicle's look component**, padded with NULs. The
//!   component is found from the vehicle's pool handle (entity `+0x9C`) by `+0x4E681D0`, through
//!   the same table as the seat component ([`crate::hooks::sites::COMPONENTS`]) but with the
//!   column byte at [`pools::component::LOOK_COLUMN`]. `_RESET_VEHICLE_NUMBER_PLATE_TEXT`'s
//!   worker reaches `+0x3D45840`, which makes a new random text and stores it there
//!   (`+0x3D458DD`); the plate's draw object builds its text from those 8 bytes (`+0x52E5370`).
//! - **Bit [`REBUILD_BIT`] of the byte at [`REBUILD`] means "build the plate again".** The draw
//!   object's slot 6 (`+0x52E5220`) tests it (`+0x52E528E`), builds the plate from the text and
//!   clears it (`+0x52E5402`); the reset sets it (`+0x3D45937`). A write here sets it too.
//! - **The game makes the text lazily**: while its first byte is 0 the draw functions make one,
//!   so a copy never drawn can read as empty.
//! - A plate part fitted on the car (category `0x48`, key `0xEE1C7E33`) is drawn with the part's
//!   own text instead: not handled here.
//!
//! Nothing of the game's is called: the byte runs in [`CODES`] vouch for the layout, and another
//! build leaves the feature off ([`supported`]). Still to be seen in the game: how often slot 6 runs,
//! which characters the plate font draws, and whether bytes after a NUL are ignored.

use crate::hooks::decode::Memory;
use crate::image::Image;
use crate::pools;
use crate::ui::code::{self, Code};

/// The plate's text in the look component: `+0x3D458DD` stores the reset's text there
/// (`48 89 86 08 05 00 00`), `+0x52E5370` builds the drawn text from 8 bytes there.
pub const TEXT: u64 = 0x508;
/// The text's bytes: the draw object copies 8 (`41 B8 08 00 00 00` at `+0x52E5370`).
pub const TEXT_BYTES: usize = 8;
/// The byte whose [`REBUILD_BIT`] asks for the plate to be built again: tested at `+0x52E528E`
/// (`F6 80 10 05 00 00 01`), set by the reset at `+0x3D45937`, cleared at `+0x52E5402`.
pub const REBUILD: u64 = 0x510;
/// "Build the plate again", in the byte at [`REBUILD`].
pub const REBUILD_BIT: u8 = 1;
/// The bytes from [`TEXT`] that must read before a write: the text and the rebuild byte, and
/// what is after it up to 16.
const CHECKED_BYTES: usize = 16;

/// The look component's lookup: the table's address loaded (`+0x4E681D0`).
pub const LOOKUP: Code = Code {
    name: "plates: the look component lookup",
    rva: 0x4E6_81D0,
    bytes: "B8 11 05 00 00 48 8D 15 D4 71 D5 05",
};
/// The look component's lookup: its column byte read at `+0x78` (`+0x4E681F4`).
pub const LOOKUP_COLUMN: Code = Code {
    name: "plates: the look component's column",
    rva: 0x4E6_81F4,
    bytes: "44 0F B6 42 78",
};
/// The plate's draw object builds its text from 8 bytes at [`TEXT`] (`+0x52E5370`).
pub const DRAW_TEXT: Code = Code {
    name: "plates: the drawn text",
    rva: 0x52E_5370,
    bytes: "41 B8 08 00 00 00 48 81 C2 08 05 00 00",
};
/// The draw object's slot 6 tests the rebuild bit (`+0x52E528E`).
pub const REBUILD_TEST: Code = Code {
    name: "plates: the rebuild test",
    rva: 0x52E_528E,
    bytes: "F6 80 10 05 00 00 01",
};
/// The reset stores its new text at [`TEXT`] (`+0x3D458DD`).
pub const RESET_STORE: Code = Code {
    name: "plates: the reset's store",
    rva: 0x3D4_58DD,
    bytes: "48 8B 00 48 89 86 08 05 00 00",
};

/// Every byte run this module's layout rests on.
pub const CODES: [&Code; 5] = [
    &LOOKUP,
    &LOOKUP_COLUMN,
    &DRAW_TEXT,
    &REBUILD_TEST,
    &RESET_STORE,
];

/// Whether this game has the plate's layout as read: every byte run of [`CODES`] holds (each is
/// checked and logged). The caller checks once and leaves the feature off when it does not.
pub fn supported(image: &Image) -> bool {
    code::all_hold(image, &CODES)
}

/// Where the plate text of the vehicle whose pool handle is `handle` is, with its
/// [`CHECKED_BYTES`] readable; none when it has no look component.
pub fn text_at(memory: &impl Memory, table: u64, handle: u32) -> Option<u64> {
    let component = pools::component(memory, table, handle, pools::component::LOOK_COLUMN)?;
    let at = component.checked_add(TEXT)?;
    memory.bytes::<CHECKED_BYTES>(at)?;
    Some(at)
}

/// The plate text of the vehicle whose pool handle is `handle`, as the game keeps it.
pub fn read(memory: &impl Memory, table: u64, handle: u32) -> Option<[u8; TEXT_BYTES]> {
    memory.bytes(text_at(memory, table, handle)?)
}

/// Whether the vehicle's plate still waits to be built again (its rebuild bit).
pub fn rebuilding(memory: &impl Memory, table: u64, handle: u32) -> Option<bool> {
    let at = text_at(memory, table, handle)?;
    Some(memory.u8(at + (REBUILD - TEXT))? & REBUILD_BIT != 0)
}

/// Write `text` as the plate of the vehicle whose pool handle is `handle` through `put(address,
/// bytes)`: the 8 bytes, then the rebuild byte with its bit set. False when it has no look
/// component or a write was refused.
pub fn write_with(
    memory: &impl Memory,
    table: u64,
    handle: u32,
    text: [u8; TEXT_BYTES],
    mut put: impl FnMut(u64, &[u8]) -> bool,
) -> bool {
    let Some(at) = text_at(memory, table, handle) else {
        return false;
    };
    let rebuild = at + (REBUILD - TEXT);
    let Some(flags) = memory.u8(rebuild) else {
        return false;
    };
    put(at, &text) && put(rebuild, &[flags | REBUILD_BIT])
}

/// [`write_with`] into the running game.
///
/// # Safety
/// Only where [`supported`] held for `image`, and on the game's main thread inside the
/// framework's script scope (the features' tick), so the game does not draw or reset the plate
/// while it is written.
pub unsafe fn write(image: &Image, table: u64, handle: u32, text: [u8; TEXT_BYTES]) -> bool {
    write_with(image, table, handle, text, |address, bytes| {
        if !crate::memory::writable(address) {
            return false;
        }
        // SAFETY: the bytes were just read through the look component the game's own lookup
        // finds (its layout checked against `CODES`), in committed writable memory, on the
        // thread the game draws from (the caller's promise).
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len()) };
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;
    use crate::pools::tests::{COMPONENTS, world};
    use crate::pools::{VEHICLE, handle};

    /// Where the tests' look components are, and how far apart.
    const LOOK_STORE: u64 = 0x63_0000;
    const LOOK_STRIDE: u64 = 0x600;
    /// The look column of the tests' vehicles (the seats are column 1).
    const LOOK: u8 = 2;
    /// The seat indices and stores of `pools::tests::world`.
    const INDICES: u64 = 0x61_0000;
    const STORES: u64 = 0x62_0000;
    /// The car in slot 1 (generation 5) has a look component; the one in slot 4 none.
    const CAR_SLOT: u32 = 1;

    /// The pools' world, with a look component (index 0) for the car in slot 1 holding `text`.
    fn plates(text: &[u8; TEXT_BYTES]) -> (Blocks, u32) {
        let mut m = world();
        let block = COMPONENTS + u64::from(VEHICLE) * 0x238;
        m.put(block + pools::component::LOOK_COLUMN, &[LOOK]);
        let columns = 3;
        m.put(
            INDICES + (u64::from(CAR_SLOT) * columns + u64::from(LOOK)) * 2,
            &0u16.to_le_bytes(),
        );
        m.put(STORES + u64::from(LOOK) * 16, &LOOK_STORE.to_le_bytes());
        m.put(
            STORES + u64::from(LOOK) * 16 + 8,
            &LOOK_STRIDE.to_le_bytes(),
        );
        m.block(LOOK_STORE, LOOK_STRIDE as usize);
        m.put(LOOK_STORE + TEXT, text);
        // The car in slot 1: generation 5, as `world` makes it live.
        let car = handle(VEHICLE, CAR_SLOT, 0xC000_0000 | 5 << 17);
        (m, car)
    }

    #[test]
    fn the_plate_is_read_through_the_look_column() {
        let (m, car) = plates(b"12ABC345");
        assert_eq!(read(&m, COMPONENTS, car), Some(*b"12ABC345"));
        assert_eq!(rebuilding(&m, COMPONENTS, car), Some(false));
        // Not the seat column's component.
        assert_ne!(
            pools::seat_component(&m, COMPONENTS, car),
            pools::component(&m, COMPONENTS, car, pools::component::LOOK_COLUMN)
        );
    }

    #[test]
    fn a_write_puts_the_text_and_sets_the_rebuild_bit() {
        let (mut m, car) = plates(b"12ABC345");
        m.put(LOOK_STORE + REBUILD, &[0x80]);
        let mut writes = Vec::new();
        assert!(write_with(
            &m,
            COMPONENTS,
            car,
            *b"ROME VI\0",
            |at, bytes| {
                writes.push((at, bytes.to_vec()));
                true
            }
        ));
        for (at, bytes) in writes {
            m.put(at, &bytes);
        }
        assert_eq!(read(&m, COMPONENTS, car), Some(*b"ROME VI\0"));
        assert_eq!(rebuilding(&m, COMPONENTS, car), Some(true));
        // The byte's other bits stay.
        assert_eq!(m.u8(LOOK_STORE + REBUILD), Some(0x81));
        // A refused write is said.
        assert!(!write_with(
            &m,
            COMPONENTS,
            car,
            *b"A\0\0\0\0\0\0\0",
            |_, _| false
        ));
    }

    #[test]
    fn a_vehicle_without_the_component_or_a_stale_handle_has_no_plate() {
        let (m, car) = plates(b"12ABC345");
        // The car in slot 4 has no look component.
        let other = handle(VEHICLE, 4, 0xC000_0000 | 1 << 17);
        assert_eq!(read(&m, COMPONENTS, other), None);
        assert!(!write_with(&m, COMPONENTS, other, *b"ROME VI\0", |_, _| {
            true
        }));
        // A handle whose slot is past the table's cells reads nothing.
        let stale = car | 0x1_0000;
        assert_eq!(read(&m, COMPONENTS, stale), None);
        // A type without the column has none.
        let mut m = m;
        let block = COMPONENTS + u64::from(VEHICLE) * 0x238;
        m.put(block + pools::component::LOOK_COLUMN, &[0xFF]);
        assert_eq!(read(&m, COMPONENTS, car), None);
    }

    #[test]
    fn the_layout_s_byte_runs_are_well_formed() {
        for code in CODES {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
        }
        // The lookup loads the component table, as the seats' lookup does: `lea rdx, [rip +
        // 0x5D571D4]` ends at `+0x4E681DC`.
        assert_eq!(
            LOOKUP.rva + 12 + 0x05D5_71D4,
            crate::hooks::sites::COMPONENTS
        );
    }
}

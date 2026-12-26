// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, commit 8e352a9 (its pull request 17): `mods/sixm/src/map_parts.rs`
// (`QUERY`, `QUERY_BODY`, `HIDE_CALLBACK`, `QUERY_TABLE`, `MOST`, `MOST_RADIUS`, `Shape`, `seen`,
// `supported`, `place_of` and `near`). Changed by the ROME VI contributors, 2026: the checks go
// through this crate's `Code` and are logged once; every read goes through the runtime's guarded
// read of the attached image; the query runs under the script native lock inside this crate's
// fault guard; the callback's list is made before the call and never grows inside it; the
// transform's three axis rows are read beside its place (ROME VI's reading, see
// `crate::map_props`); the part's type is not kept, and its console command, its hides and their
// upkeep are not taken.

//! The map's own parts near a place: the props, posts, signs and machines of the map, which are
//! not objects of the object pool. The game's model hide runs a spatial query over its sphere
//! and, for each part that reaches into it, a callback that reads the part's model; this calls
//! the same query with a callback of its own that only keeps each part's address, and reads the
//! parts after the query returned:
//!
//! - the model key at [`ARCHETYPE`] then [`MODEL_KEY`], as the hide's own callback reads it
//!   ([`HIDE_CALLBACK`]: its bytes vouch for the layout);
//! - the place at [`PLACE_IN_TRANSFORM`] of the transform [`TRANSFORM`] points at, else at the
//!   block [`PLACE_POINTER`] points at; a place that does not read as one is left out;
//! - with the transform's place, its three axis rows ([`AXES_IN_TRANSFORM`]), which
//!   [`crate::map_props::rotation_of`] takes only when they are a rotation.
//!
//! Found in the game by FasterMP for build 1.0.2.1 (the query's arguments as the model hide
//! passes them, at `+0x2761C20`; the places by scanning the parts of a pier against the query's
//! sphere). Every function is compared with its bytes before the first call; another build gets
//! nothing. Whether the axis rows are where this reads them needs checking in the game.

use std::sync::OnceLock;

use super::code::{self, Code};
use crate::image::{Image, LOWEST_ADDRESS};
use crate::map_props::Found;

/// The spatial query's entry: a jump to its body.
pub const QUERY: Code = Code {
    name: "the map's spatial query",
    rva: 0x63_7630,
    bytes: "E9 0B 00 00 00 CC",
};
/// The spatial query's body, where the entry jumps.
pub const QUERY_BODY: Code = Code {
    name: "the map's spatial query's body",
    rva: 0x63_7640,
    bytes: "56 57 53 48 83 EC 50",
};
/// The model hide's own callback: the part layout read here is the one it reads.
pub const HIDE_CALLBACK: Code = Code {
    name: "the model hide's part callback",
    rva: 0x276_1CE0,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 28 48 85 C9",
};
/// A table the model hide passes to the query (an offset from the image base).
const QUERY_TABLE: u64 = 0xAAD_4060;
/// The query's other arguments, as the model hide passes them (`+0x2761C20`); what each chooses
/// is not known.
const QUERY_KINDS: u32 = 0x1012;
const QUERY_FIRST: u32 = 3;
const QUERY_SECOND: u32 = 3;
const QUERY_THIRD: u32 = 2;
const QUERY_FOURTH: u32 = 0x20;
/// The last word of the query's shape, as the model hide sets it.
const SHAPE_LAST: u64 = 0x1_0000_0000;
/// The shape's words after its sphere.
const SHAPE_REST: usize = 8;

/// The most parts one query keeps.
pub const MOST: usize = 4096;
/// The largest sphere asked about, in metres.
pub const MOST_RADIUS: f32 = 50.0;

/// A part's archetype pointer, and the 64-bit model key in the archetype.
pub const ARCHETYPE: u64 = 0x20;
pub const MODEL_KEY: u64 = 0x60;
/// A part's transform pointer, and the place in the transform.
pub const TRANSFORM: u64 = 0x38;
pub const PLACE_IN_TRANSFORM: u64 = 0x90;
/// Where the transform's right, forward and up rows are (ROME VI's reading: the rows of the
/// 4 x 4 matrix whose last row is the place).
pub const AXES_IN_TRANSFORM: [u64; 3] = [0x60, 0x70, 0x80];
/// A part's other place: the block this points at starts with it.
pub const PLACE_POINTER: u64 = 0xF0;
/// A coordinate this near 0 is no place (an empty block).
const NEAR_ZERO: f32 = 0.01;
/// A place farther than this past the sphere is not the part's, in metres.
const PLACE_SLACK: f32 = 300.0;

/// The shape the query takes: a box around the sphere, then the sphere.
#[repr(C, align(16))]
struct Shape {
    min: [f32; 4],
    max: [f32; 4],
    sphere: [f32; 4],
    rest: [u64; SHAPE_REST],
}

/// The parts the callback saw, by address. Made with room for [`MOST`] before the query.
struct Seen {
    parts: Vec<u64>,
}

/// The query's callback, inside the game's call: it only keeps the part's address while there
/// is room, and asks for more (1).
extern "C" fn seen(part: u64, context: *mut Seen) -> u8 {
    if part != 0 && !context.is_null() {
        // SAFETY: `context` is the `Seen` that `near` passed to the query, alive for its call,
        // and nothing else touches it meanwhile.
        let seen = unsafe { &mut *context };
        if seen.parts.len() < seen.parts.capacity() {
            seen.parts.push(part);
        }
    }
    1
}

type Query = unsafe extern "C" fn(
    *mut Shape,
    extern "C" fn(u64, *mut Seen) -> u8,
    *mut Seen,
    u32,
    u64,
    u32,
    u32,
    u32,
    u32,
) -> u64;

/// Whether this build's query and the hide's callback are where they are expected (checked
/// once, and logged once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| code::all_hold(image, &[&QUERY, &QUERY_BODY, &HIDE_CALLBACK]))
}

fn floats(image: &Image, address: u64) -> Option<[f32; 3]> {
    let bytes = image.read::<12>(address)?;
    let word = |index: usize| {
        f32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().expect("4 bytes"))
    };
    Some([word(0), word(1), word(2)])
}

fn pointer(image: &Image, address: u64) -> Option<u64> {
    image.read_u64(address).filter(|at| *at > LOWEST_ADDRESS)
}

/// A part's place, and its axis rows when the place came from its transform.
fn place_of(image: &Image, part: u64, centre: [f32; 3], radius: f32) -> Option<Found> {
    let plausible = |place: [f32; 3]| {
        place
            .iter()
            .all(|value| value.is_finite() && value.abs() > NEAR_ZERO)
            && crate::map_props::distance(place, centre) <= radius + PLACE_SLACK
    };
    if let Some(transform) = pointer(image, part + TRANSFORM)
        && let Some(place) = floats(image, transform + PLACE_IN_TRANSFORM).filter(|v| plausible(*v))
    {
        let [right, forward, up] = AXES_IN_TRANSFORM.map(|at| floats(image, transform + at));
        let axes = right
            .zip(forward)
            .zip(up)
            .map(|((right, forward), up)| [right, forward, up]);
        return Some(Found {
            model: 0,
            place,
            axes,
        });
    }
    let block = pointer(image, part + PLACE_POINTER)?;
    let place = floats(image, block).filter(|v| plausible(*v))?;
    Some(Found {
        model: 0,
        place,
        axes: None,
    })
}

fn model_of(image: &Image, part: u64) -> Option<u64> {
    let archetype = image.read_u64(part + ARCHETYPE)?;
    if archetype == 0 {
        return None;
    }
    image
        .read_u64(archetype + MODEL_KEY)
        .filter(|key| *key != 0)
}

/// The map's parts that reach into the sphere, with their model and place. `None` on a build
/// whose query is not the expected one, for a sphere out of reason, or when the query faulted.
///
/// # Safety
/// On the framework's script thread, inside its scope (as every function of [`super`]).
pub unsafe fn near(image: &Image, centre: [f32; 3], radius: f32) -> Option<Vec<Found>> {
    if !supported(image)
        || !centre.iter().all(|value| value.is_finite())
        || !(radius > 0.0 && radius <= MOST_RADIUS)
    {
        return None;
    }
    let mut seen_parts = Seen {
        parts: Vec::with_capacity(MOST),
    };
    let mut rest = [0u64; SHAPE_REST];
    rest[SHAPE_REST - 1] = SHAPE_LAST;
    let mut shape = Shape {
        min: [
            centre[0] - radius,
            centre[1] - radius,
            centre[2] - radius,
            0.0,
        ],
        max: [
            centre[0] + radius,
            centre[1] + radius,
            centre[2] + radius,
            0.0,
        ],
        sphere: [centre[0], centre[1], centre[2], radius],
        rest,
    };
    let query_at = image.at(QUERY.rva);
    let table = image.at(QUERY_TABLE);
    let mut body = || {
        // SAFETY: the build-checked query, called with the arguments the model hide passes it;
        // the shape and the list live on this frame through the call.
        unsafe {
            let query: Query = std::mem::transmute(query_at as usize);
            query(
                &raw mut shape,
                seen,
                &raw mut seen_parts,
                QUERY_KINDS,
                table,
                QUERY_FIRST,
                QUERY_SECOND,
                QUERY_THIRD,
                QUERY_FOURTH,
            );
        }
    };
    // SAFETY: the caller's promise; the query's bytes were checked.
    if !unsafe { super::under_native_lock(image, "the map's spatial query", &mut body) } {
        return None;
    }
    let found = seen_parts
        .parts
        .iter()
        .filter_map(|part| {
            let model = model_of(image, *part)?;
            let place = place_of(image, *part, centre, radius)?;
            Some(Found { model, ..place })
        })
        .collect();
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake image: its bytes from `start`, zeros elsewhere.
    fn reads(start: u64, bytes: &[u8]) -> impl Fn(u64, &mut [u8]) -> bool + '_ {
        move |rva, out| {
            for (index, byte) in out.iter_mut().enumerate() {
                let at = rva + index as u64;
                *byte = at
                    .checked_sub(start)
                    .and_then(|offset| bytes.get(offset as usize))
                    .copied()
                    .unwrap_or(0);
            }
            true
        }
    }

    #[test]
    fn another_build_s_bytes_are_refused() {
        for code in [QUERY, QUERY_BODY, HIDE_CALLBACK] {
            assert!(!code::matches(&code, reads(0, &[])), "{}", code.name);
            let own: Vec<u8> = code::runs(code.bytes)
                .into_iter()
                .flat_map(|(_, run)| run)
                .collect();
            assert!(code::matches(&code, reads(code.rva, &own)), "{}", code.name);
            let mut other = own.clone();
            other[0] ^= 0xFF;
            assert!(
                !code::matches(&code, reads(code.rva, &other)),
                "{}",
                code.name
            );
        }
    }

    #[test]
    fn the_shape_is_laid_out_as_the_query_reads_it() {
        assert_eq!(std::mem::size_of::<Shape>(), 3 * 16 + SHAPE_REST * 8);
        assert_eq!(std::mem::align_of::<Shape>(), 16);
    }
}

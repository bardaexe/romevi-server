// Copyright (c) 2026 Mesyme, traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://git.gtahub.st/FasterMP/FasterMP, pull request 212, commit
// ad5be080, by Mesyme: `mods/sixm/src/car_handling_read.rs` (`c10_buf`,
// `parse_drivetrain_reads_forward_and_reverse_gears`,
// `parse_drivetrain_clamps_and_rejects_bad_values`). Changed by the ROME VI contributors, 2026:
// only the fields ROME VI reads, and the lookup's entry bytes checked against the vehicle id's kind
// test.

//! The drivetrain read from a gearbox component's bytes, and the lookup's entry check.

use super::drivetrain::{Drivetrain, MOST_GEARS, field, parse};
use super::sites::{GEARBOX_OF, entity};

/// A gearbox component's first bytes with these fields.
fn gearbox(rpm: f32, gear: u32, next_gear: u32, gears: u32) -> [u8; 0x100] {
    let mut bytes = [0u8; 0x100];
    let mut put = |at: usize, word: [u8; 4]| bytes[at..at + 4].copy_from_slice(&word);
    put(field::RPM, rpm.to_le_bytes());
    put(field::GEAR, gear.to_le_bytes());
    put(field::NEXT_GEAR, next_gear.to_le_bytes());
    put(field::GEARS, gears.to_le_bytes());
    bytes
}

#[test]
fn forward_gears_a_shift_and_reverse_are_read() {
    let first = parse(&gearbox(0.1439, 1, 1, 8)).unwrap();
    assert_eq!((first.gear, first.next_gear, first.gears), (1, 1, 8));
    assert!((first.rpm - 0.1439).abs() < 1e-5);
    let shifting = parse(&gearbox(0.6453, 2, 3, 8)).unwrap();
    assert_eq!((shifting.gear, shifting.next_gear), (2, 3));
    let reverse = parse(&gearbox(0.8607, 0, 0, 8)).unwrap();
    assert_eq!((reverse.gear, reverse.next_gear), (0, 0));
    assert!((reverse.rpm - 0.8607).abs() < 1e-5);
}

#[test]
fn the_engine_speed_is_kept_within_its_range() {
    assert_eq!(
        parse(&gearbox(1.8, 2, 3, 6)).map(|read| read.rpm),
        Some(1.0)
    );
    assert_eq!(
        parse(&gearbox(-0.3, 1, 1, 6)).map(|read| read.rpm),
        Some(0.0)
    );
}

#[test]
fn what_is_not_a_gearbox_s_reads_as_none() {
    assert_eq!(parse(&gearbox(f32::NAN, 1, 1, 6)), None);
    assert_eq!(parse(&gearbox(f32::INFINITY, 1, 1, 6)), None);
    assert_eq!(parse(&gearbox(0.5, MOST_GEARS + 1, 1, 6)), None);
    assert_eq!(parse(&gearbox(0.5, 1, MOST_GEARS + 1, 6)), None);
    assert_eq!(parse(&gearbox(0.5, 1, 1, MOST_GEARS + 1)), None);
    // Too few bytes: the gear count is past them.
    assert_eq!(parse(&gearbox(0.5, 1, 1, 6)[..field::GEARS]), None);
    assert_eq!(
        parse(&gearbox(0.5, 1, 1, 6)[..field::READ]),
        Some(Drivetrain {
            rpm: 0.5,
            gear: 1,
            next_gear: 1,
            gears: 6
        })
    );
}

#[test]
fn the_lookup_s_entry_tests_a_vehicle_s_id() {
    let (_, bytes) = GEARBOX_OF;
    // `mov eax, ecx; and eax, ID_KIND_MASK; cmp eax, ID_VEHICLE; jne`.
    assert_eq!(bytes[..3], [0x89, 0xC8, 0x25]);
    assert_eq!(bytes[3..7], entity::ID_KIND_MASK.to_le_bytes());
    assert_eq!(bytes[7], 0x3D);
    assert_eq!(bytes[8..12], entity::ID_VEHICLE.to_le_bytes());
    assert_eq!(bytes[12], 0x75);
    // Not the control component's lookup, which starts the same.
    assert_ne!(GEARBOX_OF.0, super::sites::COMPONENT_OF.0);
}

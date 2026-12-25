// Copyright (c) 2026 traidy2222, RoxiiCz and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, its pull request 1 (commit bb9f933, by RoxiiCz): the tests of
// `mods/sixm/src/traffic_lights.rs`. Changed by the ROME VI contributors, 2026: the read's
// shape, the timer's address and the cell's search are tested too.

//! The traffic lights' clock: where the read reaches, what it reads, what the cell holds.

use super::*;

/// A title's base, as the system might map one.
const BASE: usize = 0x7FF6_0000_0000;

/// The bytes at the site with the read's displacement replaced.
fn pointed(displacement: i32) -> Vec<u8> {
    let mut code = SET_CLOCK.to_vec();
    code[DISPLACEMENT_AT..READ_END].copy_from_slice(&displacement.to_le_bytes());
    code
}

#[test]
fn the_read_reaches_a_cell_within_two_gigabytes_only() {
    assert_eq!(displacement(0x1000, 0x1000 + READ_END + 0x40), Some(0x40));
    assert_eq!(
        displacement(0x10_0000, 0x10_0000 + READ_END - 0x10),
        Some(-0x10)
    );
    assert_eq!(displacement(0, 0x1_0000_0000), None);
    assert_eq!(target(0x1000, 0x40), 0x1000 + READ_END + 0x40);
    assert_eq!(target(0x10_0000, -0x10), 0x10_0000 + READ_END - 0x10);
}

#[test]
fn the_timer_is_where_this_build_s_read_takes_it() {
    // title+0x220CBB6 + 0x089B238A.
    assert_eq!(timer(BASE), BASE + 0xABB_EF40);
    assert_eq!(
        &SET_CLOCK[..DISPLACEMENT_AT],
        &[0x8B, 0x05],
        "mov eax, [rip+...]"
    );
    assert_eq!(
        &SET_CLOCK[READ_END..READ_END + 2],
        &[0x89, 0x05],
        "mov [rip+...], eax"
    );
    assert_eq!(SET_CLOCK.last(), Some(&0xC3), "ret");
}

#[test]
fn the_read_is_the_title_s_a_cell_s_or_another_build_s() {
    let site = BASE + SET_CLOCK_AT;
    assert_eq!(read_of(&SET_CLOCK, site, BASE), LightsRead::Title);
    let cell = BASE + 0x1000_0000;
    let to = displacement(site, cell).unwrap();
    assert_eq!(read_of(&pointed(to), site, BASE), LightsRead::Cell(cell));
    let mut other = SET_CLOCK.to_vec();
    other[READ_END + 2] ^= 1;
    assert_eq!(
        read_of(&other, site, BASE),
        LightsRead::Other,
        "another store"
    );
    assert_eq!(read_of(&[], site, BASE), LightsRead::Other, "not readable");
    let mut hooked = SET_CLOCK.to_vec();
    hooked[0] = 0xE9;
    assert_eq!(read_of(&hooked, site, BASE), LightsRead::Other, "a jump");
}

#[test]
fn the_cell_keeps_the_game_timer_until_a_server_says_its_clock() {
    assert_eq!(clock_value(None, 1234), 1234);
    assert_eq!(clock_value(Some(5_000), 1234), 5_000);
}

#[test]
fn the_cell_is_the_first_free_place_past_the_image_the_read_reaches() {
    let site = BASE + SET_CLOCK_AT;
    let end = BASE + 0x1234_5678;
    let first = end.next_multiple_of(ALLOCATION_STEP);
    // The first two places are taken.
    let taken = |at: usize| {
        if at < first + 2 * ALLOCATION_STEP {
            0
        } else {
            at
        }
    };
    assert_eq!(cell_near(site, end, &taken), first + 2 * ALLOCATION_STEP);
    assert_eq!(cell_near(site, end, &|_| 0), 0, "no memory");
    // Memory the system gives elsewhere, out of the read's reach, is no cell.
    assert_eq!(cell_near(site, end, &|_| 0x1000), 0);
}

// Copyright (c) 2026 traidy2222, RoxiiCz and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, its pull request 1 (commit bb9f933, by RoxiiCz):
// `mods/sixm/src/traffic_lights.rs` (`SET_CLOCK`, `displacement`, `clock_value`, `cell_near`,
// `install`, `tick`, `unload`, and their tests). Changed by the ROME VI contributors, 2026: the
// title is the image ROME VI attached and its code is read with that image's read; the timer's
// address is worked out from the checked bytes; the server's clock is the one the framework
// already reckons from the views (`romevi_session::remote`), not one sent for it; the result is
// a value the framework logs; a copy of the framework loaded again finds the cell the copy
// before pointed the read at and goes on with it.

//! The traffic lights' clock: every game on a server shows the same light at a junction at the
//! same time.
//!
//! The title's traffic lights (and the code around them that reads the same clock, some 80
//! reads) take their phase from one clock of their own, set once a frame from the game timer by
//! title+0x220CBB0: `mov eax, [timer]; mov [lights], eax; ret`. The game timer counts from each
//! game's own start, so two games showed a junction in different phases. As FasterMP's author
//! checked it in the game: the cycle at a junction is a steady 46.5 s; moving the game timer
//! 20 s on moved the light's next green 20 s earlier; pointing only that one read at a fixed
//! time held the light.
//!
//! Here that read is pointed at a cell of our own, which the framework sets each frame
//! ([`keep`]): to the server's clock while this game is in a server's world, else to the game
//! timer, so the lights are as before. Only when the bytes are this build's: another build keeps
//! its own lights. The cell is never freed, and the read stays pointed at it after the framework
//! is reloaded; the next copy finds it there and goes on with it.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::guards::patch::{self, Read};
use crate::guards::place::code;

/// The title's light clock set from the game timer, whole: `mov eax, [rip+timer]; mov
/// [rip+lights], eax; ret`. Found by FasterMP's author on build 199.
pub(super) const SET_CLOCK_AT: usize = 0x220_CBB0;
pub(super) const SET_CLOCK: [u8; 13] = [
    0x8B, 0x05, 0x8A, 0x23, 0x9B, 0x08, 0x89, 0x05, 0xB8, 0x85, 0x74, 0x08, 0xC3,
];
/// Where the timer read's 32-bit displacement is in [`SET_CLOCK`].
const DISPLACEMENT_AT: usize = 2;
/// Where the timer read ends: its displacement counts from there.
const READ_END: usize = 6;
/// How many places at the image's end, one allocation step apart, are tried for the cell.
const NEAR_TRIES: usize = 1024;
/// The step Windows reserves memory in.
const ALLOCATION_STEP: usize = 0x1_0000;

/// The cell the lights' read takes (0 until it is pointed there).
static CELL: AtomicUsize = AtomicUsize::new(0);

/// What the lights' read is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LightsRead {
    /// The title's own: the game timer.
    Title,
    /// Pointed at this cell, by this copy of the framework or one before it.
    Cell(usize),
    /// Neither: another build, or another hook.
    Other,
}

/// The displacement in a `mov eax, [rip+...]` of [`SET_CLOCK`]'s shape.
fn displacement_in(code: &[u8]) -> i32 {
    let mut bytes = [0; 4];
    bytes.copy_from_slice(&code[DISPLACEMENT_AT..READ_END]);
    i32::from_le_bytes(bytes)
}

/// The address the read at `site` takes with `displacement`.
pub(super) fn target(site: usize, displacement: i32) -> usize {
    (site + READ_END).wrapping_add_signed(displacement as isize)
}

/// The displacement from the end of the read at `site` to `cell`, if a 32-bit one reaches it.
pub(super) fn displacement(site: usize, cell: usize) -> Option<i32> {
    i32::try_from(cell as i128 - (site + READ_END) as i128).ok()
}

/// The game timer this build's read takes, in the title at `base`.
pub(super) fn timer(base: usize) -> usize {
    let site = base + SET_CLOCK_AT;
    target(site, displacement_in(&SET_CLOCK))
}

/// What the `code` at `site` (in the title at `base`) reads.
pub(super) fn read_of(code: &[u8], site: usize, base: usize) -> LightsRead {
    if code.len() != SET_CLOCK.len()
        || code[..DISPLACEMENT_AT] != SET_CLOCK[..DISPLACEMENT_AT]
        || code[READ_END..] != SET_CLOCK[READ_END..]
    {
        return LightsRead::Other;
    }
    match target(site, displacement_in(code)) {
        at if at == timer(base) => LightsRead::Title,
        cell => LightsRead::Cell(cell),
    }
}

/// The cell's value: the server's clock (its milliseconds) when there is one, else the game
/// timer. Both are 32 bits and wrap alike.
pub(super) fn clock_value(server: Option<u32>, game_timer: u32) -> u32 {
    server.unwrap_or(game_timer)
}

/// The first place at the image's end (`end`) that `allocate` gives memory at, and that the
/// read at `site` reaches.
pub(super) fn cell_near(site: usize, end: usize, allocate: &dyn Fn(usize) -> usize) -> usize {
    let from = end.next_multiple_of(ALLOCATION_STEP);
    (0..NEAR_TRIES)
        .map(|step| allocate(from + step * ALLOCATION_STEP))
        .find(|&cell| cell != 0 && displacement(site, cell).is_some())
        .unwrap_or(0)
}

/// Points the lights' read at a cell of our own, in the title at `base` (`size` bytes long),
/// or finds the cell a copy before this one pointed it at: whether it was pointed now, or why
/// it is not. The cell starts with the game timer, so nothing changes until [`keep`] says.
pub(super) fn start(read: Read<'_>, base: usize, size: usize) -> Result<bool, String> {
    let site = base + SET_CLOCK_AT;
    let now = code(read, site, SET_CLOCK.len());
    let cell = match read_of(&now, site, base) {
        LightsRead::Other => return Err("not this game build's light clock".into()),
        LightsRead::Cell(cell) if code(read, cell, size_of::<u32>()).len() == size_of::<u32>() => {
            CELL.store(cell, Ordering::Release);
            return Ok(false);
        }
        LightsRead::Cell(_) => return Err("the read points at memory that is gone".into()),
        LightsRead::Title => cell_near(site, base + size, &super::os::cell_at),
    };
    if cell == 0 {
        return Err("no memory near the game for the shared clock".into());
    }
    store(cell, game_timer(read, base));
    let to = displacement(site, cell).ok_or("the cell is out of the read's reach")?;
    // SAFETY: the build-checked read, its displacement only, rechecked with every other thread
    // stopped; the cell it then reads is ours for the process and already holds the time.
    unsafe {
        patch::replace(
            (site + DISPLACEMENT_AT) as *mut u8,
            &now[DISPLACEMENT_AT..READ_END],
            &to.to_le_bytes(),
            read,
        )
    }?;
    CELL.store(cell, Ordering::Release);
    Ok(true)
}

/// Each frame: the lights' clock, the server's (`Some`, its milliseconds) or the game timer.
pub(super) fn keep(read: Read<'_>, base: usize, server: Option<u32>) {
    let cell = CELL.load(Ordering::Acquire);
    if cell != 0 {
        store(cell, clock_value(server, game_timer(read, base)));
    }
}

/// On unload: the lights read the game timer again, as the title has them.
pub(super) fn stop(read: Read<'_>, base: usize) {
    let cell = CELL.swap(0, Ordering::AcqRel);
    if cell == 0 {
        return;
    }
    // A read already past the check takes the game timer from the cell.
    store(cell, game_timer(read, base));
    let site = base + SET_CLOCK_AT;
    if let Some(now) = displacement(site, cell) {
        // SAFETY: our own displacement, put back to the title's while every other thread is
        // stopped; the cell stays, for a read that took it before.
        let _ = unsafe {
            patch::replace(
                (site + DISPLACEMENT_AT) as *mut u8,
                &now.to_le_bytes(),
                &SET_CLOCK[DISPLACEMENT_AT..READ_END],
                read,
            )
        };
    }
}

/// The game timer now, or 0 when it can't be read.
fn game_timer(read: Read<'_>, base: usize) -> u32 {
    let mut bytes = [0; 4];
    if read(timer(base), &mut bytes) {
        u32::from_le_bytes(bytes)
    } else {
        0
    }
}

/// Sets the cell.
fn store(cell: usize, value: u32) {
    // SAFETY: the cell is four aligned bytes of a page of our own, kept for the process; the
    // title only reads it.
    unsafe { (*(cell as *const AtomicU32)).store(value, Ordering::Relaxed) };
}

#[cfg(test)]
#[path = "lights_tests.rs"]
mod tests;

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 5d596d1:
// `mods/sixm/src/stock_world.rs` (`Guard`, `STOLEN`, `GUARD_AT`, `guard_code`, `guard_in`,
// `guard`, `Live`'s `here`, `corner`, `set_f32`, `watch`, `reach`, `set_reach`, `out`,
// `back_in` and `keep_in`). Changed by the ROME VI contributors, 2026: the game is read through
// the game image ROME VI attached and checked to lie in it before a value is written; the guard's
// switch is memory of its own for the process, and the guard goes in through the guards'
// placing (every other thread stopped); its drop counter is not taken; the log is the
// framework's.

//! The game itself for `far_world`: its box, its watcher and the guard on the watcher's setter.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::{Box3, CODE, Game, HIGH, LOW, SET_WATCH, STATE, WATCH};
use crate::guards::code::{jump, jump_target};
use crate::guards::patch::Read;
use crate::guards::place::code;
use crate::image::{Image, plausible};

/// The setter's first instructions, up to the one that tests for the object: what the guard's
/// jump takes the place of (`push rsi; push rdi; sub rsp, 28h; mov rsi, [WATCH]; test rsi,
/// rsi`).
pub(crate) const STOLEN: usize = 16;
/// Where the guard's code names its switch (after `test ecx, ecx`, `jz` and `mov rax`'s opcode).
pub(crate) const SWITCH_AT: usize = 6;
/// The size of a float of the game's box, and of a corner.
const FLOAT: usize = size_of::<f32>();
const CORNER: usize = 3 * FLOAT;

/// The guard on the setter: any state but 0 is dropped while the u32 at `switch` is not 0, else
/// the setter goes on as it was. `watch` is where the pointer to the watcher is, `back` the
/// setter behind what the jump took.
pub(crate) fn guard_code(switch: usize, watch: usize, back: usize) -> Vec<u8> {
    let mut stub = vec![0x85, 0xC9]; // test ecx, ecx
    stub.extend([0x74, 0x10]); // jz own (16 bytes on)
    stub.extend([0x48, 0xB8]); // mov rax, switch
    stub.extend((switch as u64).to_le_bytes());
    stub.extend([0x83, 0x38, 0x00]); // cmp dword ptr [rax], 0
    stub.extend([0x74, 0x01]); // je own (1 byte on)
    stub.push(0xC3); // ret: the state is dropped
    // own: the setter's stolen instructions, the watcher's pointer read from its absolute place.
    stub.extend([0x56, 0x57, 0x48, 0x83, 0xEC, 0x28]); // push rsi; push rdi; sub rsp, 28h
    stub.extend([0x48, 0xBE]); // mov rsi, watch
    stub.extend((watch as u64).to_le_bytes());
    stub.extend([0x48, 0x8B, 0x36]); // mov rsi, [rsi]
    stub.extend([0x48, 0x85, 0xF6]); // test rsi, rsi
    stub.extend(jump(back)); // on to the setter's `jz`, with the flags of the test
    stub
}

/// The switch of the guard on the setter at `set`, if it is in: this copy's or the one a copy
/// before it left.
pub(crate) fn guard_in(read: Read<'_>, set: usize, watch: usize) -> Option<usize> {
    let to = jump_target(&code(read, set, crate::guards::code::JUMP_LEN))?;
    let named = code(read, to + SWITCH_AT, size_of::<u64>());
    let switch = u64::from_le_bytes(named.try_into().ok()?) as usize;
    let want = guard_code(switch, watch, set + STOLEN);
    (code(read, to, want.len()) == want && code(read, switch, FLOAT).len() == FLOAT)
        .then_some(switch)
}

/// Whether the game's code is the code the addresses were read from, asked once a run. The
/// setter may hold the guard a copy before this one left.
fn code_matches(read: Read<'_>, base: usize) -> bool {
    CODE.iter().all(|(at, bytes)| {
        code(read, base + at, bytes.len()) == *bytes
            || *at == SET_WATCH && guard_in(read, base + SET_WATCH, base + WATCH).is_some()
    })
}

/// Whether the code matched, once asked.
static MATCHES: Mutex<Option<bool>> = Mutex::new(None);
/// The guard's switch, once it was needed; none where it can't be put in.
static GUARD: OnceLock<Option<usize>> = OnceLock::new();

/// The game itself, made only where its code is the code read ([`Live::here`]).
pub(super) struct Live<'a> {
    image: &'a Image,
    base: usize,
}

impl<'a> Live<'a> {
    pub(super) fn here(image: &'a Image) -> Option<Self> {
        let base = image.base as usize;
        let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
        let mut matches = MATCHES.lock().unwrap_or_else(PoisonError::into_inner);
        let ok = *matches.get_or_insert_with(|| {
            let ok = code_matches(&read, base);
            if !ok {
                tracing::warn!(
                    "far map: the game's code is not this build's; thrown things and the \
                     out-of-bounds death stay as the game has them"
                );
            }
            ok
        });
        ok.then_some(Self { image, base })
    }

    fn read(&self) -> impl Fn(usize, &mut [u8]) -> bool + '_ {
        |at: usize, out: &mut [u8]| self.image.read_into(at as u64, out)
    }

    fn corner(&self, offset: usize) -> Option<[f32; 3]> {
        let bytes = code(&self.read(), self.base + offset, CORNER);
        (bytes.len() == CORNER).then(|| {
            std::array::from_fn(|axis| {
                let float = &bytes[axis * FLOAT..(axis + 1) * FLOAT];
                f32::from_le_bytes(float.try_into().expect("four bytes"))
            })
        })
    }

    /// Writes one float of the game's data at `offset`, if it lies in the game's image.
    fn set_f32(&self, offset: usize, value: f32) {
        if offset + FLOAT > self.image.size as usize || !offset.is_multiple_of(FLOAT) {
            return;
        }
        // SAFETY: a float of the game's own data inside its image, at an address its code
        // (checked) reads, and read just before; aligned, so the game's threads see the old
        // number or the new one.
        unsafe { AtomicU32::from_ptr((self.base + offset) as *mut u32) }
            .store(value.to_bits(), Ordering::Relaxed);
    }

    /// The object that watches the game's bounds, once the game has made it.
    fn watch(&self) -> Option<usize> {
        self.image
            .read_u64(self.base as u64 + WATCH as u64)
            .filter(|pointer| plausible(*pointer))
            .map(|pointer| pointer as usize)
    }
}

impl Game for Live<'_> {
    fn reach(&mut self) -> Option<Box3> {
        Some([self.corner(LOW)?, self.corner(HIGH)?])
    }

    fn set_reach(&mut self, reach: Box3) {
        // One number at a time: any mix of a box and a wider one lies between the two.
        for (offset, corner) in [(LOW, reach[0]), (HIGH, reach[1])] {
            for (axis, value) in corner.into_iter().enumerate() {
                self.set_f32(offset + axis * FLOAT, value);
            }
        }
    }

    fn out(&mut self) -> Option<u32> {
        self.image.read_u32((self.watch()? + STATE) as u64)
    }

    fn back_in(&mut self) {
        os::set_in_bounds(self.base + SET_WATCH);
    }

    fn keep_in(&mut self, on: bool) {
        // Not before a map needs it: elsewhere nothing of the game's is touched.
        let switch = if on {
            *GUARD.get_or_init(|| {
                let read = self.read();
                match os::guard(&read, self.base + SET_WATCH, self.base + WATCH) {
                    Ok(switch) => Some(switch),
                    Err(why) => {
                        tracing::warn!(
                            "far map: no guard on the game's bounds ({why}); it is told the \
                             player is in each frame instead"
                        );
                        None
                    }
                }
            })
        } else {
            GUARD.get().copied().flatten()
        };
        if let Some(switch) = switch {
            os::set_switch(switch, on);
        }
    }

    fn log(&mut self, text: &str) {
        tracing::info!("{text}");
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::{Read, STOLEN, guard_code, guard_in};
    use crate::guards::far_world::SETTER_HEAD;
    use crate::guards::kernel::{self, READWRITE};
    use crate::guards::place::{self, Outcome};

    /// Puts the guard on the setter at `set`, whose code was checked, or finds the one a copy
    /// before this left: its switch; or why there is none.
    pub(super) fn guard(read: Read<'_>, set: usize, watch: usize) -> Result<usize, String> {
        if let Some(there) = guard_in(read, set, watch) {
            return Ok(there);
        }
        // The switch: memory of its own, zeroed, for the process (a stub may read it).
        let switch = kernel::allocate(size_of::<u32>(), READWRITE) as usize;
        if switch == 0 {
            return Err("no memory for its switch".into());
        }
        let stub = guard_code(switch, watch, set + STOLEN);
        let put = place::install(read, set, &SETTER_HEAD[..STOLEN], STOLEN, &stub);
        match (put, guard_in(read, set, watch)) {
            (Outcome::In | Outcome::AlreadyIn, Some(found)) => Ok(found),
            (outcome, _) => Err(outcome.to_string()),
        }
    }

    /// Turns the guard's switch on or off.
    pub(super) fn set_switch(switch: usize, on: bool) {
        // SAFETY: the guard's own switch, memory of ours that stays for the process; the stub
        // only reads it.
        unsafe { AtomicU32::from_ptr(switch as *mut u32) }.store(u32::from(on), Ordering::Relaxed);
    }

    /// The game's own way back into its bounds: its setter, with 0.
    pub(super) fn set_in_bounds(setter: usize) {
        // SAFETY: the setter's own bytes, and that it takes one number, were checked
        // (`Live::here`), and it does nothing without its object. It takes the object's own
        // lock, which the game's update holds too; this runs on the game's main thread.
        let set: extern "win64" fn(u32) = unsafe { std::mem::transmute(setter) };
        set(0);
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    use super::Read;

    pub(super) fn guard(_read: Read<'_>, _set: usize, _watch: usize) -> Result<usize, String> {
        Err("the guard needs Windows on x86-64".into())
    }

    pub(super) fn set_switch(_switch: usize, _on: bool) {}

    pub(super) fn set_in_bounds(_setter: usize) {}
}

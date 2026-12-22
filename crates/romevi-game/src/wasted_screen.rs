// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit ebc68c72:
// `mods/sixm/src/wasted_screen.rs` (`stub`, `put_in`, `supported`, `tick`'s switch). Changed by
// the ROME VI contributors, 2026: the hook is put in once at attach, from the game image ROME VI
// attached, with the guards' patching (every other thread stopped); its switch lives on a page of
// its own apart from the stub, which is made read and execute; a hook left by a copy before a
// reload is found and used again; and the framework, not a resource, says when to hide.

//! The Wasted screen hidden while the player is dead: the game's HUD render phase skipped.
//!
//! The game runs each of its render phases through one function ([`INVOKE`]), called with a
//! record whose 32-bit phase number is at [`PHASE_AT`]. The HUD's phase ([`PHASE_HUD`]) draws the
//! Wasted text. The function's first seven bytes ([`ENTRY`], two whole instructions with no
//! relative operand) move to a stub on memory of its own near the title, and the entry jumps
//! there. For every call the stub does:
//!
//! ```text
//!   cmp dword [rcx+1Ch], 30 ; jne run
//!   mov rax, switch ; cmp byte [rax], 0 ; je run
//!   xor eax, eax ; ret             ; the HUD's phase skipped
//! run: the seven moved bytes ; jmp INVOKE+7
//! ```
//!
//! `rax`, `edx` and the flags are written by the moved bytes anyway; no other register is
//! touched. Nothing is skipped until the switch is set ([`hide`]), which the framework does only
//! while the player is dead and the server's `wasted_screen` is off; the red screen is the game's
//! screen effects, which the framework stops itself meanwhile. The phase also draws the rest of
//! the HUD (the minimap, the wheels) and the pause menu: while hidden, they are not drawn either.
//!
//! The offset and the bytes hold for the supported build only; the entry is checked against
//! [`ENTRY`] first, and on a build where it differs nothing is changed. What hiding does on the
//! screen needs checking in the game.

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::guards::code::jump;
use crate::guards::patch::Read;
use crate::guards::place::code;
use crate::image::Image;

/// The title's function that runs one render phase (title+0x43C3890), as the game's own render
/// loop calls it. From the porting source's findings for this build; unchecked in ROME VI.
pub const INVOKE: usize = 0x43C_3890;
/// Its first seven bytes: `mov edx, [rcx+18h]; mov rax, [rcx+8]`.
pub const ENTRY: [u8; 7] = [0x8B, 0x51, 0x18, 0x48, 0x8B, 0x41, 0x08];
/// The HUD's render phase: the one that draws the Wasted text.
pub const PHASE_HUD: u8 = 30;
/// Where the phase number is in the record the function is called with.
pub const PHASE_AT: u8 = 0x1C;

/// `jmp rel32`: the near jump the entry gets, and its length.
const NEAR_JUMP: u8 = 0xE9;
const NEAR_JUMP_LEN: usize = 5;
/// `nop`: what fills the entry's bytes after the jump.
const NOP: u8 = 0x90;
/// Where the switch's address is in the stub (after `cmp`, `jne` and `mov rax`'s opcode).
const SWITCH_IMMEDIATE_AT: usize = 8;

/// The switch the stub reads (0 before the hook is in).
static SWITCH: AtomicUsize = AtomicUsize::new(0);

/// The stub's code: reads the byte at `switch`, and goes on into the function at `resume`.
pub fn stub(switch: usize, resume: usize) -> Vec<u8> {
    let mut code = vec![0x83, 0x79, PHASE_AT, PHASE_HUD]; // cmp dword [rcx+1Ch], 30
    code.extend_from_slice(&[0x75, 0x12]); // jne run (18 bytes on)
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax, switch
    code.extend_from_slice(&(switch as u64).to_le_bytes());
    code.extend_from_slice(&[0x80, 0x38, 0x00]); // cmp byte [rax], 0
    code.extend_from_slice(&[0x74, 0x03]); // je run (3 bytes on)
    code.extend_from_slice(&[0x31, 0xC0]); // xor eax, eax
    code.push(0xC3); // ret
    code.extend_from_slice(&ENTRY); // run:
    code.extend_from_slice(&jump(resume));
    code
}

/// The entry's new bytes: a near jump from `at` to `to`, and `nop`s to [`ENTRY`]'s length; none
/// when `to` is out of a near jump's reach.
pub fn near_jump(at: usize, to: usize) -> Option<[u8; ENTRY.len()]> {
    let relative = i32::try_from(to as i64 - (at + NEAR_JUMP_LEN) as i64).ok()?;
    let mut bytes = [NOP; ENTRY.len()];
    bytes[0] = NEAR_JUMP;
    bytes[1..NEAR_JUMP_LEN].copy_from_slice(&relative.to_le_bytes());
    Some(bytes)
}

/// Where the near jump at the start of `code`, which is at `at`, goes; none when it is not one.
pub fn near_jump_target(at: usize, code: &[u8]) -> Option<usize> {
    if code.first() != Some(&NEAR_JUMP) {
        return None;
    }
    let relative = i32::from_le_bytes(code.get(1..NEAR_JUMP_LEN)?.try_into().ok()?);
    Some((at + NEAR_JUMP_LEN).wrapping_add_signed(relative as isize))
}

/// The switch of the hook at `at`, if it is this one: a near jump to the stub made for it. After
/// a reload it is the copy before's.
pub(crate) fn ours(read: Read<'_>, at: usize) -> Option<usize> {
    let to = near_jump_target(at, &code(read, at, NEAR_JUMP_LEN))?;
    let immediate = code(read, to + SWITCH_IMMEDIATE_AT, size_of::<u64>());
    let switch = u64::from_le_bytes(immediate.try_into().ok()?) as usize;
    let want = stub(switch, at + ENTRY.len());
    (code(read, to, want.len()) == want && code(read, switch, 1).len() == 1).then_some(switch)
}

/// Puts the hook in at `at`, or finds the one a copy before this left in: its switch, and
/// whether it was put in now; or why there is none.
pub(crate) fn hook(read: Read<'_>, at: usize) -> Result<(usize, bool), String> {
    if let Some(switch) = ours(read, at) {
        return Ok((switch, false));
    }
    let now = code(read, at, ENTRY.len());
    if now != ENTRY {
        return Err(format!(
            "the render phase's entry is not as expected: {now:02X?}"
        ));
    }
    let switch = os::page();
    if switch == 0 {
        return Err("no memory for the switch".into());
    }
    let placed = os::stub_near(at, &stub(switch, at + ENTRY.len()))?;
    let bytes = near_jump(at, placed).ok_or("the stub is out of a near jump's reach")?;
    // SAFETY: the seven bytes of the title's entry, checked above and rechecked with every other
    // thread stopped; the jump leads to a stub that runs them itself.
    let put = unsafe { crate::guards::patch::replace(at as *mut u8, &ENTRY, &bytes, read) };
    // Only a hook that reads this switch counts as in. The stub's memory is kept for the
    // process either way: it may have been published.
    match ours(read, at) {
        Some(found) if found == switch => Ok((switch, true)),
        _ => Err(format!(
            "cannot verify the hook ({})",
            put.err().unwrap_or("not ours")
        )),
    }
}

/// Puts the hook in, once, over the game the runtime mapped: whether it was put in now (or found
/// from before a reload, its switch cleared), or why it is not in. Call at attach.
pub fn install(image: &Image) -> Result<bool, String> {
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    let (switch, new) = hook(&read, image.base as usize + INVOKE)?;
    set(switch, false);
    SWITCH.store(switch, Ordering::Release);
    Ok(new)
}

/// Whether the hook is in.
pub fn active() -> bool {
    SWITCH.load(Ordering::Acquire) != 0
}

/// Skips the HUD's render phase (`true`) or draws it again. Nothing without the hook.
pub fn hide(on: bool) {
    let switch = SWITCH.load(Ordering::Acquire);
    if switch != 0 {
        set(switch, on);
    }
}

/// On unload: the HUD drawn again, unless a new copy says otherwise.
pub fn stop() {
    let switch = SWITCH.swap(0, Ordering::AcqRel);
    if switch != 0 {
        set(switch, false);
    }
}

/// Writes the byte the stub reads.
pub(crate) fn set(switch: usize, on: bool) {
    // SAFETY: the byte of the hook's own page, which stays for the process; the stub only reads it.
    unsafe { std::ptr::write_volatile(switch as *mut u8, u8::from(on)) };
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use crate::guards::kernel::{self, COMMIT_RESERVE, EXECUTE_READ, READWRITE, VirtualAlloc};

    /// A page.
    const PAGE: usize = 4096;
    /// The system's allocation granularity: where a page asked for at an address may start.
    const GRANULARITY: usize = 0x1_0000;
    /// How far from the entry the stub may be for a near jump, with room to spare.
    const REACH: usize = 0x7F00_0000;

    /// A new zeroed page of our own, read and written, for as long as the game runs; 0 when
    /// there is no memory for it.
    pub(super) fn page() -> usize {
        kernel::allocate(PAGE, READWRITE) as usize
    }

    /// `stub` on a new page within a near jump of `near`, made read and execute; never freed.
    pub(super) fn stub_near(near: usize, stub: &[u8]) -> Result<usize, String> {
        let at = free_page_near(near).ok_or("no memory near the title")?;
        // SAFETY: a new page of our own, larger than the stub, made read and execute before
        // anyone may jump to it.
        unsafe {
            std::ptr::copy_nonoverlapping(stub.as_ptr(), at, stub.len());
            if !kernel::protect(at, stub.len(), EXECUTE_READ) {
                return Err("the stub could not be protected".into());
            }
        }
        kernel::flush(at, stub.len());
        Ok(at as usize)
    }

    /// A new read-and-write page within [`REACH`] of `near`, looked for below it first.
    fn free_page_near(near: usize) -> Option<*mut u8> {
        let start = near.saturating_sub(REACH) / GRANULARITY * GRANULARITY;
        let end = near.saturating_add(REACH);
        (start..end).step_by(GRANULARITY).find_map(|hint| {
            // SAFETY: asks for new memory at a free address; touches nothing of anyone else's.
            let at = unsafe { VirtualAlloc(hint as *mut _, PAGE, COMMIT_RESERVE, READWRITE) };
            (!at.is_null()).then_some(at.cast::<u8>())
        })
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn page() -> usize {
        0
    }

    pub(super) fn stub_near(_near: usize, _stub: &[u8]) -> Result<usize, String> {
        Err("the hook needs Windows on x86-64".into())
    }
}

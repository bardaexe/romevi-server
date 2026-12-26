// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script native lock: every native handler of this build takes it first and lets it
//! go last (`GET_CLOSEST_VEHICLE`'s handler, `+0x4A824C0`: `call +0x4B40` on `+0xAAD44E0`, then
//! a tail jump to `+0x4D9DAB0` on it). A native that faults half-way through never lets it go:
//! every later native, the game's own scripts' too, waits for it forever (`+0x4B40`'s slow path
//! ends in `WaitForSingleObject`), and the game freezes. So any fault inside a native ends the
//! game (`crate::natives::fault_checked`); what this module reads of the lock after the fault
//! ([`after_fault`]) only says, in the log, whether the lock was still held.
//!
//! The lock (read with a disassembler): a u64 at `+0xAAD44E0` whose high 32 bits are the owning
//! thread's index (`0xFFFFFFFF` free), its depth (u32) at `+0x10`. Taking it (`+0x4B40`): the
//! thread's index is the u32 at `+0x1454` of the game's thread-local block, -1 until a first lock
//! gives the thread one; the same owner takes it again by adding one to the depth, another waits
//! for it free and sets itself with depth 1. Letting it go (`+0x4D9DAB0`) takes one from the
//! depth and frees it at 0.
//!
//! The thread-local block: `+0x4B40` gets it through a stub of the game's loader
//! (`call <stub>; mov rax, [rax]`), and the stub is `mov rax, gs:[0x58]; lea rax, [rax + 0x68];
//! ret`: slot 13 of the thread's TLS array, not the first. [`slot`] reads the stub the same way
//! the game's code reaches it, so it follows the game, and checks the slot against this thread's
//! id. [`check`], run once on the thread natives run on, takes the lock through the game's own
//! `+0x4B40` and compares the owner it set with [`me`]; when they differ, [`trusted`] stays false
//! and no reading of the lock after a fault is believed.
//!
//! What this cannot see: another lock a native takes and never lets go.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::image::Image;

/// The lock, from the image base.
pub const SCRIPT_LOCK: u64 = 0xAAD_44E0;
/// Taking and letting go of it: `fn(lock)`.
pub const ACQUIRE: u64 = 0x4B40;
pub const RELEASE: u64 = 0x4D9_DAB0;
/// The depth's offset in the lock.
const DEPTH: u64 = 0x10;
/// The thread's index in the game's thread-local block.
const THREAD_INDEX: u64 = 0x1454;
/// No owner.
pub const FREE: u32 = 0xFFFF_FFFF;
/// TLS slots searched when the game's code does not say which one is its.
const SLOTS: u64 = 128;
/// Bytes of `+0x4B40` searched for its call of the stub and its read of the thread's index.
const ACQUIRE_BYTES: usize = 48;
/// Bytes of the loader's stub read.
const STUB_BYTES: usize = 32;
/// A TLS slot's size: the TLS array holds a pointer per slot.
const SLOT_BYTES: u64 = 8;

/// x86-64 encodings [`call_target`] and [`slot_from_stub`] read.
mod x86 {
    /// `call rel32`: the opcode, and the whole instruction's length.
    pub const CALL_REL32: u8 = 0xE8;
    pub const CALL_BYTES: usize = 5;
    /// The `gs` segment prefix, `REX.W`, `mov r64, r/m64`, `lea` and `ret`.
    pub const GS_PREFIX: u8 = 0x65;
    pub const REX_W: u8 = 0x48;
    pub const MOV_FROM_MEMORY: u8 = 0x8B;
    pub const LEA: u8 = 0x8D;
    pub const RET: u8 = 0xC3;
    /// A SIB byte with no base and no index: a 32-bit displacement alone.
    pub const SIB_DISPLACEMENT_ONLY: u8 = 0x25;
    /// The TEB's `ThreadLocalStoragePointer`: `gs:[0x58]`.
    pub const TEB_TLS_ARRAY: u8 = 0x58;
    /// A ModRM byte's `mod` and `rm` fields, and their value when a SIB byte follows with
    /// `mod` 00.
    pub const MOD_AND_RM: u8 = 0xC7;
    pub const SIB_FOLLOWS: u8 = 0x04;
    /// A ModRM byte's `reg` field (bits 3 to 5) and `rm` field (bits 0 to 2), and its `mod`
    /// field (bits 6 and 7).
    pub const REG_SHIFT: u8 = 3;
    pub const REGISTER_MASK: u8 = 7;
    pub const MOD_SHIFT: u8 = 6;
    /// `mod` 01 and 10: an 8-bit and a 32-bit displacement follow.
    pub const MOD_DISPLACEMENT_8: u8 = 1;
    pub const MOD_DISPLACEMENT_32: u8 = 2;
    /// `rsp` as a base: the encoding that means a SIB byte follows.
    pub const SIB_REGISTER: u8 = 4;
}

/// The lock as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub owner: u32,
    pub depth: u32,
}

impl State {
    pub const FREE: State = State {
        owner: FREE,
        depth: 0,
    };
}

/// The lock now.
pub fn state(image: &Image) -> Option<State> {
    let word = image.read_u64(image.at(SCRIPT_LOCK))?;
    let depth = image.read_u32(image.at(SCRIPT_LOCK + DEPTH))?;
    Some(State {
        owner: (word >> 32) as u32,
        depth,
    })
}

/// Where a `call rel32` among `code` (read at `at`) goes: the first one.
pub fn call_target(code: &[u8], at: u64) -> Option<u64> {
    let start = code.iter().position(|&byte| byte == x86::CALL_REL32)?;
    let rel = i32::from_le_bytes(
        code.get(start + 1..start + x86::CALL_BYTES)?
            .try_into()
            .ok()?,
    );
    at.checked_add(start as u64 + x86::CALL_BYTES as u64)?
        .checked_add_signed(i64::from(rel))
}

/// The TLS slot a stub of the game's loader gives the address of: `mov r, gs:[0x58]`
/// (`65 48 8B /r` with a bare 32-bit displacement), then `lea r, [r + disp]` into the same
/// register, then `ret`. `disp / 8` is the slot.
pub fn slot_from_stub(code: &[u8]) -> Option<u64> {
    let [
        x86::GS_PREFIX,
        x86::REX_W,
        x86::MOV_FROM_MEMORY,
        modrm,
        x86::SIB_DISPLACEMENT_ONLY,
        x86::TEB_TLS_ARRAY,
        0,
        0,
        0,
        rest @ ..,
    ] = code
    else {
        return None;
    };
    // `mod` 00 and `rm` 100: a SIB byte follows, whose 0x25 is a displacement alone.
    if modrm & x86::MOD_AND_RM != x86::SIB_FOLLOWS {
        return None;
    }
    let register = (modrm >> x86::REG_SHIFT) & x86::REGISTER_MASK;
    let [x86::REX_W, x86::LEA, lea, rest @ ..] = rest else {
        return None;
    };
    // The same register as destination and base, and not one that needs a SIB byte.
    if (lea >> x86::REG_SHIFT) & x86::REGISTER_MASK != register
        || lea & x86::REGISTER_MASK != register
        || register == x86::SIB_REGISTER
    {
        return None;
    }
    let (displacement, rest) = match lea >> x86::MOD_SHIFT {
        x86::MOD_DISPLACEMENT_8 => (u64::from(*rest.first()?), rest.get(1..)?),
        x86::MOD_DISPLACEMENT_32 => (
            u64::from(u32::from_le_bytes(rest.get(..4)?.try_into().ok()?)),
            rest.get(4..)?,
        ),
        _ => return None,
    };
    (rest.first() == Some(&x86::RET)
        && displacement.is_multiple_of(SLOT_BYTES)
        && displacement / SLOT_BYTES < SLOTS)
        .then_some(displacement / SLOT_BYTES)
}

/// Which slot holds the game's block, given the slot the game's code names (if it could be read)
/// and, for a slot, the thread index its block holds (`index_at`): the named slot unless its
/// block holds an index that is neither this thread's id nor none yet; else the first slot whose
/// block holds this thread's id.
pub fn choose_slot(
    named: Option<u64>,
    index_at: impl Fn(u64) -> Option<u32>,
    thread: u32,
) -> Option<u64> {
    if let Some(slot) = named
        && let Some(index) = index_at(slot)
        && (index == thread || index == FREE)
    {
        return Some(slot);
    }
    (0..SLOTS).find(|&slot| index_at(slot) == Some(thread))
}

/// The slot, once known.
static SLOT: AtomicU64 = AtomicU64::new(u64::MAX);

/// The TLS slot of the game's thread-local block, read from the game's own code and checked on
/// this thread ([`choose_slot`]). Kept once found.
pub fn slot(image: &Image) -> Option<u64> {
    let known = SLOT.load(Ordering::Relaxed);
    if known < SLOTS {
        return Some(known);
    }
    let named = named_slot(image);
    let found = choose_slot(named, |slot| index_via(image, slot), current_thread())?;
    SLOT.store(found, Ordering::Relaxed);
    if named == Some(found) {
        tracing::info!("the game's thread block is in TLS slot {found}, as its own code says");
    } else {
        tracing::warn!(
            "the game's code names TLS slot {named:?} for its thread block, but this thread's id is in slot {found}: slot {found} is used"
        );
    }
    Some(found)
}

/// The slot `+0x4B40`'s stub names, if its code is as expected (and reads the thread's index
/// where this module does).
fn named_slot(image: &Image) -> Option<u64> {
    let at = image.at(ACQUIRE);
    let mut code = [0u8; ACQUIRE_BYTES];
    if !image.read_into(at, &mut code) {
        return None;
    }
    let reads_index = code
        .windows(4)
        .any(|window| window == (THREAD_INDEX as u32).to_le_bytes());
    if !reads_index {
        return None;
    }
    let stub = call_target(&code, at)?;
    let mut code = [0u8; STUB_BYTES];
    image
        .read_into(stub, &mut code)
        .then(|| slot_from_stub(&code))
        .flatten()
}

/// The thread index in the block of `slot` on this thread.
fn index_via(image: &Image, slot: u64) -> Option<u32> {
    let block = image.read_u64(tls_array()?.checked_add(slot * SLOT_BYTES)?)?;
    image.read_u32(block.checked_add(THREAD_INDEX)?)
}

/// The game's thread-local block of the calling OS thread (through [`slot`], the game's own TLS
/// slot): each of the game's worker threads has its own.
pub fn block(image: &Image) -> Option<u64> {
    let block = image.read_u64(tls_array()?.checked_add(slot(image)? * SLOT_BYTES)?)?;
    (block != 0).then_some(block)
}

/// This thread's index as the game's lock knows it; none until the game gave it one.
pub fn me(image: &Image) -> Option<u32> {
    let index = index_via(image, slot(image)?)?;
    (index != FREE).then_some(index)
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn tls_array() -> Option<u64> {
    let array: u64;
    // SAFETY: reads this thread's TEB field `ThreadLocalStoragePointer` (`gs:[0x58]`); no
    // memory is touched besides the TEB, which is always mapped for the running thread.
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags));
    }
    (array != 0).then_some(array)
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn tls_array() -> Option<u64> {
    None
}

/// The calling thread's id, as Windows gives it.
#[cfg(windows)]
pub(crate) fn current_thread() -> u32 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: no arguments, no memory.
    unsafe { GetCurrentThreadId() }
}

#[cfg(not(windows))]
pub(crate) fn current_thread() -> u32 {
    0
}

/// What [`check`] found.
const UNCHECKED: u8 = 0;
const AGREES: u8 = 1;
const DIFFERS: u8 = 2;
static CHECKED: AtomicU8 = AtomicU8::new(UNCHECKED);

/// Whether [`check`] ran and found that the lock's owner, taken by this thread, is [`me`].
pub fn trusted() -> bool {
    CHECKED.load(Ordering::Relaxed) == AGREES
}

/// What [`check`] saw while the lock was held by this thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The owner the game set is this thread's index as [`me`] reads it.
    Agrees { slot: u64, index: u32 },
    /// It is not: the slot or the offsets are wrong for this build.
    Differs {
        slot: Option<u64>,
        held: Option<State>,
        me: Option<u32>,
    },
    /// The lock could not be taken or read (its code is not as expected, or it faulted).
    Failed(&'static str),
}

/// The verdict on what was read while this thread held the lock.
pub fn agrees(held: Option<State>, me: Option<u32>) -> bool {
    matches!((held, me), (Some(held), Some(me)) if held.owner == me && held.depth >= 1)
}

/// Take the lock through the game's own `+0x4B40`, read its owner and [`me`], let it go through
/// `+0x4D9DAB0`; remember whether they agree ([`trusted`]). Logs what it found. Once is enough;
/// later calls return the first answer's kind without taking the lock again.
///
/// # Safety
/// On a thread the game runs natives on, inside the framework's script scope, where taking the
/// game's native lock is what every native does.
pub unsafe fn check(image: &Image) -> Check {
    let slot = slot(image);
    let Some(slot) = slot else {
        CHECKED.store(DIFFERS, Ordering::Relaxed);
        tracing::error!(
            "the game's native lock: its thread block was not found on this thread, so whether a \
             native that fails held the lock cannot be read; every native that fails ends the game"
        );
        return Check::Failed("no thread block");
    };
    let mut taken = Taken {
        acquire: image.at(ACQUIRE),
        release: image.at(RELEASE),
        lock: image.at(SCRIPT_LOCK),
        image,
        held: None,
        me: None,
    };
    // SAFETY: the caller's promise; `taken` lives on this frame through the call, and the two
    // functions are the game's own, called as its natives call them.
    let outcome = unsafe { crate::guard::call(take_and_read, (&raw mut taken).cast()) };
    let check = match outcome {
        Err(fault) => {
            tracing::error!(
                "the game's native lock could not be taken to check it ({fault}); every native that fails ends the game"
            );
            Check::Failed("the lock faulted")
        }
        Ok(()) if agrees(taken.held, taken.me) => Check::Agrees {
            slot,
            index: taken.me.unwrap_or(FREE),
        },
        Ok(()) => Check::Differs {
            slot: Some(slot),
            held: taken.held,
            me: taken.me,
        },
    };
    match check {
        Check::Agrees { slot, index } => {
            CHECKED.store(AGREES, Ordering::Relaxed);
            tracing::info!(
                "the game's native lock is checked: taken by this thread, its owner is {index}, this thread's index in TLS slot {slot}"
            );
        }
        Check::Differs { slot, held, me } => {
            CHECKED.store(DIFFERS, Ordering::Relaxed);
            tracing::error!(
                "the game's native lock does not read as expected: taken by this thread it reads \
                 {held:?}, but this thread's index (TLS slot {slot:?}) reads {me:?}. Whether a \
                 native that fails held the lock cannot be read; every native that fails ends the game"
            );
        }
        Check::Failed(_) => CHECKED.store(DIFFERS, Ordering::Relaxed),
    }
    check
}

struct Taken<'a> {
    acquire: u64,
    release: u64,
    lock: u64,
    image: &'a Image,
    held: Option<State>,
    me: Option<u32>,
}

unsafe extern "C" fn take_and_read(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is the `Taken` of `check`, on its frame; the functions are the game's
    // lock functions, each `fn(lock)`. A fault ends the call through the guard.
    unsafe {
        let taken = &mut *argument.cast::<Taken>();
        let acquire: unsafe extern "C" fn(u64) = std::mem::transmute(taken.acquire as usize);
        let release: unsafe extern "C" fn(u64) = std::mem::transmute(taken.release as usize);
        acquire(taken.lock);
        taken.held = state(taken.image);
        taken.me = me(taken.image);
        release(taken.lock);
    }
}

/// Whether a native that faulted left the lock held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// This thread holds it, deeper than before the call: the native never let it go.
    Yes,
    /// This thread does not hold it more than before.
    No,
    /// It cannot be told: the lock or this thread's index could not be read, or [`check`] did
    /// not find them agreeing.
    Unknown,
}

/// Whether a fault left the lock held by this thread, given the lock before the call and after
/// the fault, and this thread's index after the fault (a first lock may have given it one): it
/// is when this thread owns it now and did not before, or owns it deeper than before.
pub fn held_by_fault(before: State, after: State, me: Option<u32>) -> bool {
    let Some(me) = me else {
        return false;
    };
    after.owner == me && (before.owner != me || after.depth > before.depth)
}

/// [`Held`] from what was read: `trusted` is [`trusted`].
pub fn judge(before: State, after: Option<State>, me: Option<u32>, trusted: bool) -> Held {
    let Some(after) = after.filter(|_| trusted) else {
        return Held::Unknown;
    };
    match me {
        Some(_) if held_by_fault(before, after, me) => Held::Yes,
        Some(_) => Held::No,
        // No index yet: this thread never took it, so it holds it only if nobody does.
        None if after.owner == FREE => Held::No,
        None => Held::Unknown,
    }
}

/// [`judge`] read from the game: `before` as [`state`] gave it ahead of the call.
pub fn after_fault(image: &Image, before: Option<State>) -> Held {
    judge(
        before.unwrap_or(State::FREE),
        state(image),
        me(image),
        trusted(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_left_the_lock_held_only_when_this_thread_took_it_and_kept_it() {
        let me = Some(7);
        let held = |owner, depth| State { owner, depth };
        // Free before, ours after: the faulting native took it.
        assert!(held_by_fault(State::FREE, held(7, 1), me));
        // Ours before (an outer native's), deeper after: taken again and kept.
        assert!(held_by_fault(held(7, 1), held(7, 2), me));
        // Ours before and as deep after: the faulting native did not keep it.
        assert!(!held_by_fault(held(7, 1), held(7, 1), me));
        // Free after, or another thread's: not ours.
        assert!(!held_by_fault(State::FREE, State::FREE, me));
        assert!(!held_by_fault(State::FREE, held(3, 1), me));
        // This thread has no index: it never took the lock.
        assert!(!held_by_fault(State::FREE, held(7, 1), None));
    }

    #[test]
    fn what_is_read_after_a_fault_counts_only_once_the_check_agreed() {
        let held = |owner, depth| State { owner, depth };
        let tid = Some(0x1F2C);
        assert_eq!(
            judge(State::FREE, Some(held(0x1F2C, 1)), tid, true),
            Held::Yes
        );
        assert_eq!(judge(State::FREE, Some(State::FREE), tid, true), Held::No);
        assert_eq!(judge(State::FREE, Some(State::FREE), None, true), Held::No);
        assert_eq!(
            judge(State::FREE, Some(held(9, 1)), None, true),
            Held::Unknown
        );
        assert_eq!(judge(State::FREE, None, tid, true), Held::Unknown);
        // The bug this guards against: every thread's index read as 0 (the wrong TLS slot), so
        // a lock held by the faulting thread looked let go. Unchecked, nothing is believed.
        assert_eq!(
            judge(State::FREE, Some(held(0x1F2C, 1)), Some(0), false),
            Held::Unknown
        );
        assert_eq!(
            judge(State::FREE, Some(State::FREE), tid, false),
            Held::Unknown
        );
    }

    #[test]
    fn the_check_agrees_only_when_the_owner_set_is_this_thread_s_index() {
        let held = Some(State {
            owner: 0x1F2C,
            depth: 1,
        });
        assert!(agrees(held, Some(0x1F2C)));
        // Slot 0 of the TLS array: the block's index read 0 on every thread.
        assert!(!agrees(held, Some(0)));
        assert!(!agrees(held, None));
        assert!(!agrees(Some(State::FREE), Some(FREE)));
        assert!(!agrees(None, Some(0x1F2C)));
    }

    /// The supported build's bytes: `+0x4B40`'s first 40, and its loader's two stubs at
    /// image − 0x10000 (one for `rax`, one for `rcx`).
    const ACQUIRE_CODE: &str =
        "41574156565755534883ec288b691c488b19e8a9b4feff0f1f40004889ce488b008bb85414000083";
    const STUB_RAX: &str = "65488b042558000000488d8068000000c3";
    const STUB_RCX: &str = "65488b0c2558000000488d8968000000c3";

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn the_game_s_own_code_names_tls_slot_13() {
        let base = 0x7FFF_01C0_0000u64;
        let acquire = bytes(ACQUIRE_CODE);
        // `call` at +0x13 of `+0x4B40`: to the stub 0x10000 below the image.
        assert_eq!(call_target(&acquire, base + ACQUIRE), Some(base - 0x1_0000));
        assert!(
            acquire
                .windows(4)
                .any(|w| w == (THREAD_INDEX as u32).to_le_bytes())
        );
        assert_eq!(slot_from_stub(&bytes(STUB_RAX)), Some(13));
        assert_eq!(slot_from_stub(&bytes(STUB_RCX)), Some(13));
        // A short `lea` too; and nothing else passes for a stub.
        assert_eq!(
            slot_from_stub(&bytes("65488b042558000000488d4008c3")),
            Some(1)
        );
        for other in [
            // `lea` into another register.
            "65488b042558000000488d8868000000c3",
            // No `ret` after it.
            "65488b042558000000488d806800000090",
            // Not 8-aligned.
            "65488b042558000000488d4004c3",
            // `gs:[0x60]`.
            "65488b042560000000488d8068000000c3",
            "",
        ] {
            assert_eq!(slot_from_stub(&bytes(other)), None, "{other}");
        }
    }

    #[test]
    fn the_slot_named_by_the_game_is_kept_unless_this_thread_s_id_is_elsewhere() {
        let thread = 0x1F2C;
        // As the clothing probe found: slot 0's block reads 0, slot 13's this thread's id.
        let blocks = |slot: u64| match slot {
            0 => Some(0),
            13 => Some(thread),
            _ => None,
        };
        assert_eq!(choose_slot(Some(13), blocks, thread), Some(13));
        // Named by the code but not given an index yet: still the slot.
        assert_eq!(choose_slot(Some(13), |_| Some(FREE), thread), Some(13));
        // The code could not be read: the slot that holds this thread's id.
        assert_eq!(choose_slot(None, blocks, thread), Some(13));
        // The named slot holds another thread's index: the one with ours wins.
        assert_eq!(choose_slot(Some(0), blocks, thread), Some(13));
        // Nowhere: none, and nothing read from the lock is believed.
        assert_eq!(choose_slot(Some(0), |_| Some(0), thread), None);
    }
}

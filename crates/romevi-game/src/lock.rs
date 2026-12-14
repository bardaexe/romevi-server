//! The game's script native lock: every native handler of this build takes it first and lets it
//! go last (`GET_CLOSEST_VEHICLE`'s handler, `+0x4A824C0`: `call +0x4B40` on `+0xAAD44E0`, then
//! a tail jump to `+0x4D9DAB0` on it). A native that faults half-way through never lets it go:
//! every later native, the game's own scripts' too, would wait for it forever. So a fault is
//! checked against the lock ([`held_by_fault`]), and one that left it held ends the game (the
//! client says which resource and native) rather than freezing it.
//!
//! The lock (read with a disassembler): a u64 at `+0xAAD44E0` whose high 32 bits are the owning
//! thread's index (`0xFFFFFFFF` free), its depth (u32) at `+0x10`. Taking it (`+0x4B40`): the
//! thread's index is the u32 at `+0x1454` of the game's thread-local block (the first slot of the
//! thread's TLS array, `gs:[0x58]`), -1 until a first lock gives the thread one; the same owner
//! takes it again by adding one to the depth, another waits for it free and sets itself with
//! depth 1. Letting it go (`+0x4D9DAB0`) takes one from the depth and frees it at 0.
//!
//! What this cannot see: another lock a native takes and never lets go.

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

/// This thread's index as the game's lock knows it; none until the game gave it one.
pub fn me(image: &Image) -> Option<u32> {
    let array = tls_array()?;
    let block = image.read_u64(array)?;
    let index = image.read_u32(block.checked_add(THREAD_INDEX)?)?;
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

/// Whether a fault left the lock held by this thread, given the lock before the call and after
/// the fault, and this thread's index after the fault (a first lock may have given it one): it
/// is when this thread owns it now and did not before, or owns it deeper than before.
pub fn held_by_fault(before: State, after: State, me: Option<u32>) -> bool {
    let Some(me) = me else {
        return false;
    };
    after.owner == me && (before.owner != me || after.depth > before.depth)
}

/// [`held_by_fault`] read from the game: `before` as [`state`] gave it ahead of the call.
pub fn left_held(image: &Image, before: Option<State>) -> bool {
    let (Some(after), me) = (state(image), me(image)) else {
        return false;
    };
    held_by_fault(before.unwrap_or(State::FREE), after, me)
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
}

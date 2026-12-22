// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script natives: the functions its scripts call. The framework calls their handlers
//! directly, with the same call context the game's script VM passes, and only from the game's
//! script thread (see `owner`).

use crate::image::Image;

mod catalog;
pub use catalog::CATALOG;

/// One native: the 64-bit id its handler embeds, and where the handler is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Native {
    pub id: u64,
    pub offset: u64,
}

/// What a handler receives: argument slots, result slots and how many arguments there are.
#[repr(C)]
struct Context {
    args: *mut u64,
    results: *mut u64,
    argc: u32,
    result_slots: u32,
}

/// Argument slots a call may use; the game's own calls never pass more.
pub const MAX_ARGS: usize = 24;
pub const RESULT_SLOTS: usize = 4;

/// Start a new instance of a script by name hash: `(hash, 0, stack size)` -> thread id.
pub const START_SCRIPT: usize = 93;
/// Set the current script thread's priority: `(priority)`.
pub const SET_THREAD_PRIORITY: usize = 94;
/// End a script thread: `(thread id)`.
pub const TERMINATE_THREAD: usize = 95;

/// `mov rcx, imm64`'s opcode, and `mov [rax], rcx`: a handler's id is the immediate between them.
const MOV_RCX_IMM64: [u8; 2] = [0x48, 0xB9];
const MOV_RAX_POINTEE_RCX: [u8; 3] = [0x48, 0x89, 0x08];
/// Those two instructions with the 8-byte id.
const IDENTITY_BYTES: usize = 13;
/// The bytes of a handler searched for its id: its first kilobyte.
const HANDLER_BYTES: usize = 1024;
/// The alignment the game's native call wants of the argument and result cells.
const CELL_ALIGNMENT: usize = 16;

/// How a handler identifies itself: `mov rcx, <id>; mov [rax], rcx` within its first kilobyte.
pub fn identifies(code: &[u8], id: u64) -> bool {
    let mut pattern = [0u8; IDENTITY_BYTES];
    pattern[..2].copy_from_slice(&MOV_RCX_IMM64);
    pattern[2..10].copy_from_slice(&id.to_le_bytes());
    pattern[10..].copy_from_slice(&MOV_RAX_POINTEE_RCX);
    code.windows(pattern.len()).any(|window| window == pattern)
}

/// A bit per catalogue entry: which natives are present in this build as expected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verified(u128);

impl Verified {
    /// Check every handler in the running game.
    pub fn check(image: &Image) -> Self {
        let mut verified = 0u128;
        let mut code = vec![0u8; HANDLER_BYTES];
        for (index, native) in CATALOG.iter().enumerate() {
            if image.read_into(image.at(native.offset), &mut code) && identifies(&code, native.id) {
                verified |= 1 << index;
            }
        }
        Self(verified)
    }

    pub fn has(self, index: usize) -> bool {
        index < CATALOG.len() && self.0 & (1 << index) != 0
    }

    /// Whether every listed native is present.
    pub fn all(self, indices: &[usize]) -> bool {
        indices.iter().all(|&index| self.has(index))
    }

    /// The natives that are missing, for the log.
    pub fn missing(self) -> Vec<usize> {
        (0..CATALOG.len())
            .filter(|&index| !self.has(index))
            .collect()
    }
}

/// Call native `index` with `args` (each a 64-bit slot: integers, handles, pointers, or an f32 in
/// the low half) and return its result slots.
///
/// # Safety
/// Only on the game's script thread, inside the framework's script scope, after [`Verified`]
/// confirmed this native, and with the argument count and kinds this native expects.
pub unsafe fn call(image: &Image, index: usize, args: &[u64]) -> [u64; RESULT_SLOTS] {
    let native = CATALOG[index];
    let mut slots = [0u64; MAX_ARGS];
    slots[..args.len()].copy_from_slice(args);
    let mut results = [0u64; RESULT_SLOTS];
    let mut context = Context {
        args: slots.as_mut_ptr(),
        results: results.as_mut_ptr(),
        argc: args.len() as u32,
        result_slots: RESULT_SLOTS as u32,
    };
    // SAFETY: the caller guarantees the script context; the handler reads `argc` slots and writes
    // at most `result_slots`, both of which live on this stack frame for the call.
    unsafe {
        let handler: unsafe extern "C" fn(*mut Context) =
            std::mem::transmute(image.at(native.offset) as usize);
        handler(&mut context);
    }
    results
}

/// Result cells a call by handler has room for: more than any native of this build fills.
pub const RESULT_CELLS: usize = 16;

/// Why [`invoke`] did not return a native's results.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// The handler at that offset is not the native's: another game build.
    #[error("this game build has no such native")]
    Absent,
    /// The native faulted (a wrong argument, most often). Every native holds the game's native
    /// lock while it runs ([`crate::lock`]), and one stopped half-way may never let it go: no
    /// native, the game's own included, could run again. Only returned when no [`on_fault`]
    /// handler is set; that handler ends the game first.
    #[error("the native failed in the game with {0}, so the game cannot go on")]
    Faulted(crate::guard::Fault, crate::lock::Held),
}

/// What runs when a call into the game faults while it may hold the game's native lock: given
/// the native's id (none for one of the framework's own calls into the game), the fault and
/// whether the lock was left held as far as it can be read, it ends the game.
pub type OnFault = fn(Option<u64>, crate::guard::Fault, crate::lock::Held) -> !;

static ON_FAULT: std::sync::OnceLock<OnFault> = std::sync::OnceLock::new();

/// Set what ends the game when a native faults. Once.
pub fn on_fault(handler: OnFault) {
    let _ = ON_FAULT.set(handler);
}

/// A guarded call into the game that takes the game's native lock (a native, or the framework's
/// own call under it) failed with `fault`; `before` is the lock before it. The handler set by
/// [`on_fault`] ends the game, whatever the lock reads: a fault inside a native is never gone on
/// from, since the lock may be held (and if it reads let go, what the native did is half done).
/// Without a handler the fault is [`Refused::Faulted`].
pub fn fault_checked(
    image: &Image,
    id: Option<u64>,
    before: Option<crate::lock::State>,
    fault: crate::guard::Fault,
) -> Refused {
    let held = crate::lock::after_fault(image, before);
    if let Some(crash) = crate::crashes::at(image.base, fault.at) {
        tracing::error!(
            "the fault is a known crash of the game, {}: {} (docs/framework/CRASHES.md)",
            crash.id,
            crash.what
        );
    }
    if let Some(handler) = ON_FAULT.get() {
        handler(id, fault, held);
    }
    Refused::Faulted(fault, held)
}

/// Call the native whose handler is at `offset`, if it is the one registered as `id`, with the
/// first `count` of `args` laid out as the game's script VM lays them out (an entity and a
/// vector two cells each); its results land in `results`. The call is guarded
/// ([`crate::guard`]): a native that faults ends the game ([`fault_checked`]), since it may have
/// left the game's native lock held.
///
/// This is how the natives outside [`CATALOG`] are called: the whole table of the supported
/// build (`romevi_natives`) names each by id and handler. The cells are the call's
/// own memory (`romevi_natives::Call::buffers`), not this function's: the handler
/// reads and writes nothing ROME VI did not set aside for this one call.
///
/// # Safety
/// Only on the game's script thread, inside the framework's script scope, with the cells this
/// native expects; `args` and `results` are aligned to 16 bytes, and every pointer among the
/// cells points to memory that lives through the call and is large enough for what the native
/// reads or writes there, placed where the native expects it (a script object's address is 8
/// past a 16-byte boundary, since the game loads its vectors with aligned instructions), with
/// the class header the native reads at offset 0 when it reads one.
pub unsafe fn invoke(
    image: &Image,
    id: u64,
    offset: u64,
    args: &mut [u64; MAX_CALL_ARGS],
    count: usize,
    results: &mut [u64; RESULT_CELLS],
) -> Result<(), Refused> {
    if offset >= crate::image::MIN_IMAGE_SIZE {
        return Err(Refused::Absent);
    }
    let mut code = [0u8; HANDLER_BYTES];
    if !image.read_into(image.at(offset), &mut code) || !identifies(&code, id) {
        return Err(Refused::Absent);
    }
    if count > MAX_CALL_ARGS {
        return Err(Refused::Absent);
    }
    debug_assert!(
        (args.as_ptr() as usize).is_multiple_of(CELL_ALIGNMENT)
            && (results.as_ptr() as usize).is_multiple_of(CELL_ALIGNMENT)
    );
    let mut context = Context {
        args: args.as_mut_ptr(),
        results: results.as_mut_ptr(),
        argc: count as u32,
        result_slots: RESULT_CELLS as u32,
    };
    // SAFETY: the handler is this native's (its id is in its code); the caller guarantees
    // the script context and the cells. It reads `argc` cells and writes its result cells,
    // both the caller's for the call; the context lives on this stack frame. A handler takes
    // one pointer.
    let before = crate::lock::state(image);
    unsafe {
        let handler: unsafe extern "C" fn(*mut std::ffi::c_void) =
            std::mem::transmute(image.at(offset) as usize);
        crate::guard::call(handler, (&raw mut context).cast())
            .map_err(|fault| fault_checked(image, Some(id), before, fault))?;
    }
    Ok(())
}

/// Cells on a 16-byte boundary, as [`invoke`] takes them.
#[repr(C, align(16))]
struct Aligned<const N: usize>([u64; N]);

/// [`invoke`] for the framework's own fixed calls, whose cells it lays out itself (the async
/// creation natives, `DELETE_ENTITY`): `cells` are copied into aligned cells for the call, and
/// the results come back.
///
/// # Safety
/// As [`invoke`]; every cell that is an address must point at memory of the caller's that
/// lives through the call and is large enough for what the native reads or writes there.
pub unsafe fn invoke_cells(
    image: &Image,
    id: u64,
    offset: u64,
    cells: &[u64],
) -> Result<[u64; RESULT_CELLS], Refused> {
    if cells.len() > MAX_CALL_ARGS {
        return Err(Refused::Absent);
    }
    let mut args = Aligned([0u64; MAX_CALL_ARGS]);
    args.0[..cells.len()].copy_from_slice(cells);
    let mut results = Aligned([0u64; RESULT_CELLS]);
    // SAFETY: the caller's promise; both arrays are aligned and live through the call.
    unsafe { invoke(image, id, offset, &mut args.0, cells.len(), &mut results.0) }?;
    Ok(results.0)
}

/// Argument cells a call by handler may fill: more than any native of this build takes
/// (`romevi_natives::CALL_CELLS`, which a test holds equal).
pub const MAX_CALL_ARGS: usize = 64;

/// An f32 argument.
pub fn float(value: f32) -> u64 {
    u64::from(value.to_bits())
}

/// An f32 result.
pub fn as_float(slot: u64) -> f32 {
    f32::from_bits(slot as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handler_is_recognized_by_its_embedded_id_only() {
        let id = 0xD1F0_E988_2BD4_2914u64;
        let mut code = vec![0x90u8; 64];
        code[20..22].copy_from_slice(&[0x48, 0xB9]);
        code[22..30].copy_from_slice(&id.to_le_bytes());
        code[30..33].copy_from_slice(&[0x48, 0x89, 0x08]);
        assert!(identifies(&code, id));
        assert!(!identifies(&code, id ^ 1));
        code[32] = 0x09;
        assert!(!identifies(&code, id));
    }

    #[test]
    fn the_catalogue_has_distinct_natives_inside_the_image() {
        for (i, a) in CATALOG.iter().enumerate() {
            assert!(a.offset < crate::image::MIN_IMAGE_SIZE);
            for b in &CATALOG[i + 1..] {
                assert_ne!(a.offset, b.offset);
                assert_ne!(a.id, b.id);
            }
        }
    }

    #[test]
    fn floats_travel_in_the_low_half_of_a_slot() {
        assert_eq!(as_float(float(1.5)), 1.5);
        assert_eq!(float(1.0) >> 32, 0);
    }

    #[test]
    fn verified_bits_report_missing_natives() {
        let verified = Verified(0b101);
        assert!(verified.has(0) && !verified.has(1) && verified.has(2));
        assert!(verified.all(&[0, 2]) && !verified.all(&[0, 1]));
        assert_eq!(verified.missing().len(), CATALOG.len() - 2);
    }
}

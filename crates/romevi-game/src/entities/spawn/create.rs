// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The create and give tasks: the calling program's token, the strong handles that hold a task,
//! and a creation's progress.

use super::*;
use crate::image::Image;
use std::ffi::c_void;

/// Pins an object to a strong handle: `(holder, object)`.
pub(super) const PIN: u64 = 0x381_A110;
/// Releases a strong handle: `(holder)`.
pub(super) const UNPIN: u64 = 0x205_D410;
/// Task types, as the record hash at +0x10 of the program's type records.
pub(super) const PED_TASK: u64 = 0x50C4_00F3_3D4A_0D55;
pub(super) const VEHICLE_TASK: u64 = 0xB160_382E_3F59_FF92;
pub(super) const OBJECT_TASK: u64 = 0x5A67_CA80_1EB4_3EC7;
pub(super) const GIVE_TASK: u64 = 0x8DD8_5191_8FCD_CCA4;
/// The natives that start a creation or a give: (hash, handler).
pub(super) const CREATE_PED: (u64, u64) = (0x84FA_C91E_D5FE_7B56, 0x4BC_8CF0);
pub(super) const CREATE_VEHICLE: (u64, u64) = (0xE964_9529_58DE_F7B3, 0x4A8_0260);
/// `VI_CREATE_OBJECT_ASYNC` (also named `CREATE_OBJECT_NO_OFFSET`).
pub(super) const CREATE_OBJECT: (u64, u64) = (0xB5D9_3148_0F97_5EE7, 0x4C1_29C0);
/// `VI_GIVE_ITEM_TO_PED_ASYNC`.
pub(super) const GIVE_ITEM: (u64, u64) = (0xF6B9_0B9A_3B4F_8493, 0x4A8_7F20);
/// The reason a give names: `joaat("Default")`, as the game's own weapon cheats give.
pub const GIVE_REASON: u32 = 0xE4DF_46D5;
/// A give's mode: the ped's usual quantity of the item (1 would be exactly the amount).
pub(super) const GIVE_USUAL_QUANTITY: u32 = 2;
/// Frames a creation may take before it is given up.
pub const MAX_FRAMES: u32 = 300;
/// The task's status byte when it is done.
pub(super) const DONE: u64 = 5;
/// The worker thread's script context in the game's thread block ([`crate::lock::block`]).
pub(super) const BLOCK_SCRIPT: u64 = 0x1478;
/// In a script context: the thread it is bound to, and the top of its stack of script frames.
pub(super) const CONTEXT_THREAD: u64 = 0x08;
pub(super) const CONTEXT_TOP: u64 = 0x48;
/// In a script context: the two stack addresses a frame keeps (read from a context's first
/// frame in the dump).
pub(super) const CONTEXT_STACK: [u64; 2] = [0x28, 0x30];
/// The context's method that gives the calling program, from its vtable.
pub(super) const PROGRAM_OF: u64 = 0x20;
/// The global that holds the strong-handle table of handle mode 2, the one the pin helper uses.
pub(super) const HANDLES: u64 = 0xABC_3B80 + 0xA0 + 2 * 8;
/// In a script frame ([`ScriptFrame`]): the program it runs, the field that is not 0 in a live
/// frame, and the frame's size (the next one down is that far below).
const FRAME_PROGRAM: u64 = 8;
const FRAME_LIVE: u64 = 0x18;
const FRAME_BYTES: u64 = 0x38;
/// In a script program: its count of task type ranges, and the pointer to them.
const PROGRAM_RANGE_COUNT: u64 = 0x144;
const PROGRAM_RANGES: u64 = 0x148;
/// A task type range: 24 bytes, `{module, _, first token, end}`; the first token and the end
/// are u32s at 16 and 20.
const RANGE_BYTES: usize = 24;
const RANGE_FIRST: usize = 16;
const RANGE_END: usize = 20;
/// The most ranges read of one program.
const MAX_RANGES: u32 = 64;
/// In a module: the pointer to its type records.
const MODULE_RECORDS: u64 = 0x30;
/// A type record's size, and where its type hash (u64) is.
const TYPE_RECORD: usize = 136;
const RECORD_HASH: usize = 0x10;
/// The tokens kept in [`TOKENS`].
const CACHED_TOKENS: usize = 16;

/// Why a creation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failed {
    #[error(
        "the framework's script program could not be found, or the game did not take it as the calling program"
    )]
    NoProgram,
    #[error("this script program has no create task type")]
    NoTaskType,
    #[error("the create native is not in this build")]
    Absent,
    #[error("the create native faulted")]
    Faulted,
    #[error("the create native gave no task that could be held")]
    NoTask,
    #[error("the game refused the creation")]
    Refused,
    #[error("the creation did not finish in time")]
    TimedOut,
}

/// What a creation is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Waiting,
    /// The entity, as natives take it (two cells: low, high); 0 for a give, which makes none.
    Done(u128),
    Failed(Failed),
}

/// One creation (or give) in progress: its task, held until done.
pub struct Creation {
    /// The strong handle's holder, where the engine keeps it; boxed so it never moves.
    pub(super) holder: Box<[u64; 4]>,
    pub(super) frames: u32,
    pub(super) finished: bool,
    /// Whether the task makes an entity (a give does not).
    pub(super) makes_entity: bool,
}

/// What a guarded call into the engine takes and gives.
#[repr(C)]
pub(super) struct EngineCall {
    pub(super) function: u64,
    pub(super) first: u64,
    pub(super) second: u64,
    pub(super) result: u64,
}

/// `function(first, second)` with the Microsoft x64 convention the game's code uses.
unsafe extern "C" fn engine_call(argument: *mut c_void) {
    // SAFETY: `argument` is an `EngineCall` on the caller's stack, and its function an address
    // in the game's code the caller chose; a fault ends the call through the guard.
    unsafe {
        let call = &mut *argument.cast::<EngineCall>();
        let function: unsafe extern "C" fn(u64, u64) -> u64 =
            std::mem::transmute(call.function as usize);
        call.result = function(call.first, call.second);
    }
}

/// Call the game's `function(first, second)`, guarded.
///
/// # Safety
/// `function` must be a function of the game's that takes two arguments and may run on this
/// thread now.
pub(super) unsafe fn call(function: u64, first: u64, second: u64) -> Option<u64> {
    let mut call = EngineCall {
        function,
        first,
        second,
        result: 0,
    };
    // SAFETY: the caller's promise; `call` lives on this frame through the call.
    unsafe { crate::guard::call(engine_call, (&raw mut call).cast()) }
        .ok()
        .map(|()| call.result)
}

pub(super) fn in_image(image: &Image, address: u64) -> bool {
    address >= image.base && address < image.base + image.size
}

/// A script frame as the game's context keeps them, 0x38 bytes: `+8` the program it runs, `+0x10`
/// and `+0x18` stack addresses (`+0x18` not 0 marks a live frame), `+0x28` -1. Given to the
/// framework's scope for the length of a create or give native, so the game's own lookup of the
/// calling program ([`PROGRAM_OF`]) finds the framework's program.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptFrame(pub [u64; 7]);

impl ScriptFrame {
    /// A live frame of `program`, with the context's two stack addresses (`stack`); a 0 among
    /// them is made 1, so the frame still reads as live.
    pub fn new(program: u64, stack: [u64; 2]) -> Self {
        let live = |value: u64| value.max(1);
        Self([
            0,
            program,
            live(stack[0]),
            live(stack[1]),
            live(stack[1]),
            u64::MAX,
            0,
        ])
    }
}

/// What the game's lookup (`+0x3DD2E0`) answers for a context whose top frame is at `top`:
/// down from `top`, the first frame whose `+0x18` is not 0, and its program. `read` reads a
/// u64; none when the walk leaves readable memory, or after `limit` frames.
pub fn walk(top: u64, limit: usize, read: impl Fn(u64) -> Option<u64>) -> Option<u64> {
    let mut frame = top;
    for _ in 0..limit {
        if read(frame.checked_add(FRAME_LIVE)?)? != 0 {
            return read(frame.checked_add(FRAME_PROGRAM)?);
        }
        frame = frame.checked_sub(FRAME_BYTES)?;
    }
    None
}

/// The program `thread` runs, if it is one whose task types can be found.
pub(super) fn program_of(image: &Image, thread: u64) -> Option<u64> {
    let program = image.read_u64(thread.checked_add(crate::script::field::PROGRAM as u64)?)?;
    let count = image.read_u32(program.checked_add(PROGRAM_RANGE_COUNT)?)?;
    let ranges = image.read_u64(program.checked_add(PROGRAM_RANGES)?)?;
    (count > 0 && image.read::<RANGE_BYTES>(ranges).is_some()).then_some(program)
}

/// Write `value` at `address`, guarded.
///
/// # Safety
/// `address` must be a u64 of the game's that may be written now.
pub(super) unsafe fn write(address: u64, value: u64) -> bool {
    #[repr(C)]
    struct Write {
        address: u64,
        value: u64,
    }
    unsafe extern "C" fn store(argument: *mut c_void) {
        // SAFETY: `argument` is a `Write` on the caller's stack; the address is the caller's
        // promise, and a fault ends the call through the guard.
        unsafe {
            let write = &*argument.cast::<Write>();
            (write.address as *mut u64).write_volatile(write.value);
        }
    }
    let mut write = Write { address, value };
    // SAFETY: the caller's promise; `write` lives on this frame through the call.
    unsafe { crate::guard::call(store, (&raw mut write).cast()) }.is_ok()
}

/// The calling OS thread's script context, if it is bound to `thread` (the scope put it there),
/// and the address of its lookup of the calling program.
pub(super) fn context(image: &Image, thread: u64) -> Option<(u64, u64)> {
    let block = crate::lock::block(image)?;
    let context = image.read_u64(block.checked_add(BLOCK_SCRIPT)?)?;
    if context == 0 || image.read_u64(context.checked_add(CONTEXT_THREAD)?)? != thread {
        return None;
    }
    let table = image.read_u64(context)?;
    let method = image.read_u64(table.checked_add(PROGRAM_OF)?)?;
    (in_image(image, table) && in_image(image, method)).then_some((context, method))
}

/// Run `body` (a create or give native) with the framework's program as the calling program:
/// the context gets [`ScriptFrame`] of `program` as its top frame, checked through the game's
/// own lookup, and its old top back afterwards.
///
/// # Safety
/// Inside the framework's script scope of `thread`, on the thread running it.
pub(super) unsafe fn as_program<T>(
    image: &Image,
    thread: u64,
    program: u64,
    body: impl FnOnce() -> Result<T, Failed>,
) -> Result<T, Failed> {
    let (context, method) = context(image, thread).ok_or(Failed::NoProgram)?;
    let top = context + CONTEXT_TOP;
    let old = image.read_u64(top).ok_or(Failed::NoProgram)?;
    let stack = CONTEXT_STACK.map(|at| image.read_u64(context + at).unwrap_or(0));
    let frame = Box::new(ScriptFrame::new(program, stack));
    // SAFETY: `top` is the context's own field, read just now; it is put back below before
    // anything else can run on this context (the scope is the framework's until it leaves).
    if !unsafe { write(top, std::ptr::from_ref(&*frame) as u64) } {
        return Err(Failed::NoProgram);
    }
    // SAFETY: the game's own method of this context, with it as `this`; guarded.
    let found = unsafe { call(method, context, 0) };
    let outcome = if found == Some(program) {
        body()
    } else {
        tracing::warn!(
            "the game's lookup of the calling script program gave {found:#X?}, not the framework's {program:#X}"
        );
        Err(Failed::NoProgram)
    };
    // SAFETY: as above.
    unsafe { write(top, old) };
    drop(frame);
    outcome
}

/// The program's token for a task type: its type ranges are 24-byte entries
/// `{module, _, first token, end}` (count at +0x144, entries at +0x148); a module's 136-byte
/// type records are at `[module + 0x30]`, each with its type hash at +0x10.
pub fn token(image: &Image, program: u64, task_type: u64) -> Option<u32> {
    const RECORD: u64 = TYPE_RECORD as u64;
    const CHUNK: u32 = 4096;
    let count = image
        .read_u32(program + PROGRAM_RANGE_COUNT)?
        .min(MAX_RANGES);
    let ranges = image.read_u64(program + PROGRAM_RANGES)?;
    let mut records = vec![0u8; (RECORD * u64::from(CHUNK)) as usize];
    for index in 0..u64::from(count) {
        let Some(entry) = image.read::<RANGE_BYTES>(ranges + index * RANGE_BYTES as u64) else {
            continue;
        };
        let module = u64::from_le_bytes(entry[0..8].try_into().ok()?);
        let first = u32::from_le_bytes(entry[RANGE_FIRST..RANGE_END].try_into().ok()?);
        let end = u32::from_le_bytes(entry[RANGE_END..RANGE_BYTES].try_into().ok()?);
        let Some(table) = image.read_u64(module + MODULE_RECORDS) else {
            continue;
        };
        let mut at = first;
        while at < end {
            let n = (end - at).min(CHUNK);
            let bytes = &mut records[..(RECORD * u64::from(n)) as usize];
            if !image.read_into(table + u64::from(at - first) * RECORD, bytes) {
                break;
            }
            if let Some(k) = find_type(bytes, task_type) {
                return Some(at + k);
            }
            at += n;
        }
    }
    None
}

/// The index of the 136-byte record whose type hash (+0x10) is `task_type`.
pub(super) fn find_type(records: &[u8], task_type: u64) -> Option<u32> {
    records
        .as_chunks::<TYPE_RECORD>()
        .0
        .iter()
        .position(|record| record[RECORD_HASH..RECORD_HASH + 8] == task_type.to_le_bytes())
        .map(|k| k as u32)
}

/// Tokens found, by program and task type.
pub(super) static TOKENS: std::sync::Mutex<Vec<(u64, u64, u32)>> =
    std::sync::Mutex::new(Vec::new());

pub(super) fn cached_token(image: &Image, program: u64, task_type: u64) -> Option<u32> {
    let mut tokens = TOKENS.lock().ok()?;
    if let Some((_, _, token)) = tokens
        .iter()
        .find(|(p, t, _)| *p == program && *t == task_type)
    {
        return Some(*token);
    }
    let found = token(image, program, task_type)?;
    if tokens.len() == CACHED_TOKENS {
        tokens.remove(0);
    }
    tokens.push((program, task_type, found));
    Some(found)
}

impl Creation {
    /// Start creating a ped of `model` at `position`, facing `heading` (degrees).
    ///
    /// `model` here and in [`Creation::vehicle`] and [`Creation::object`] is the game's 64-bit
    /// model key, as `GET_ENTITY_MODEL` gives it and `romevi_session::natives::model_key` makes
    /// it from the model's name; never the name's 32-bit hash (joaat), which the game does not
    /// take for a model. The callers pass keys only: the server's registry holds keys, whether
    /// a script gave a name or a key, and a player's own entities are read with
    /// `GET_ENTITY_MODEL`.
    ///
    /// # Safety
    /// On the game's script thread, inside the framework's script scope (from `Owner::tick`).
    pub unsafe fn ped(
        image: &Image,
        model: u64,
        position: [f32; 3],
        heading: f32,
    ) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        unsafe {
            Self::start(image, CREATE_PED, PED_TASK, |token| {
                ped_cells(model, position, heading, token)
            })
        }
    }

    /// Start creating a vehicle of `model` at `position`, facing `heading` (degrees).
    ///
    /// # Safety
    /// As [`Creation::ped`].
    pub unsafe fn vehicle(
        image: &Image,
        model: u64,
        position: [f32; 3],
        heading: f32,
    ) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        unsafe {
            Self::start(image, CREATE_VEHICLE, VEHICLE_TASK, |token| {
                vehicle_cells(model, position, heading, token)
            })
        }
    }

    /// Start creating an object (a prop) of `model` at `position`.
    ///
    /// # Safety
    /// As [`Creation::ped`].
    pub unsafe fn object(image: &Image, model: u64, position: [f32; 3]) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        unsafe {
            Self::start(image, CREATE_OBJECT, OBJECT_TASK, |token| {
                object_cells(model, position, token)
            })
        }
    }

    /// Start giving `ped` the item `item`: a weapon's key is the 32-bit hash of its upper-case
    /// `WEAPONSPEC_` name. It is done when [`Creation::poll`] gives `Done(0)`; the game refuses
    /// an item it does not know.
    ///
    /// # Safety
    /// As [`Creation::ped`]; `ped` is a ped of the game's.
    pub unsafe fn give(image: &Image, ped: u128, item: u32) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        let mut give = unsafe {
            Self::start(image, GIVE_ITEM, GIVE_TASK, |token| {
                give_cells(ped, item, token)
            })
        }?;
        give.makes_entity = false;
        Ok(give)
    }

    pub(super) unsafe fn start<const N: usize>(
        image: &Image,
        (id, offset): (u64, u64),
        task_type: u64,
        cells: impl Fn(u32) -> [u64; N],
    ) -> Result<Self, Failed> {
        // The framework's own script thread, whose scope this runs in, and its program: the
        // same whichever of the game's worker threads ticks.
        let thread = crate::script::scoped().ok_or(Failed::NoProgram)?;
        let program = program_of(image, thread).ok_or(Failed::NoProgram)?;
        let token = cached_token(image, program, task_type).ok_or(Failed::NoTaskType)?;
        // SAFETY: the caller's promise for the thread and scope; the cells are the native's,
        // none of them an address.
        let results = unsafe {
            as_program(image, thread, program, || {
                crate::natives::invoke_cells(image, id, offset, &cells(token)).map_err(|refused| {
                    match refused {
                        crate::natives::Refused::Absent => Failed::Absent,
                        crate::natives::Refused::Faulted(..) => Failed::Faulted,
                    }
                })
            })
        }?;
        let task = results[0];
        if image.read::<0x40>(task).is_none() {
            return Err(Failed::NoTask);
        }
        let mut holder = Box::new([0u64; 4]);
        // SAFETY: the engine's own strong-handle helper, with a holder that lives as long as
        // this creation and the task the native just gave; guarded.
        unsafe { call(image.at(PIN), holder.as_mut_ptr() as u64, task) }.ok_or(Failed::NoTask)?;
        if holder[0] as u32 == 0 {
            return Err(Failed::NoTask);
        }
        Ok(Self {
            holder,
            frames: 0,
            finished: false,
            makes_entity: true,
        })
    }

    /// Where the strong handle points now (the runtime moves objects), through the table the
    /// pin used ([`HANDLES`]), whichever thread asks.
    pub(super) fn task(&self, image: &Image) -> Option<u64> {
        let context = image.read_u64(image.at(HANDLES))?;
        let slots = image.read_u64(context + 0x1610)?;
        let stride = image.read_u32(context + 0x161C)?;
        let handle = self.holder[0] as u32;
        let slot =
            image.read_u64(slots + u64::from((handle >> 4) & 0xFF_FFFF) * u64::from(stride))?;
        Some(slot & 0x00FF_FFFF_FFFF_FFFF)
    }

    /// Once a frame: whether the entity is there (or the item given). Task layout: status byte
    /// at +0x12 (3 running, 5 done), the error at +0x20 (0 when none), the entity at +0x28.
    ///
    /// # Safety
    /// As [`Creation::ped`].
    pub unsafe fn poll(&mut self, image: &Image) -> Progress {
        if self.finished {
            return Progress::Failed(Failed::TimedOut);
        }
        self.frames += 1;
        let task = self.task(image);
        if let Some(bytes) = task.and_then(|task| image.read::<56>(task)) {
            let cell = |i: usize| {
                u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap_or_default())
            };
            if (cell(2) >> 16) & 0xFF == DONE {
                self.finished = true;
                // SAFETY: the engine's helper with the holder it filled; only now the task is done.
                unsafe { call(image.at(UNPIN), self.holder.as_mut_ptr() as u64, 0) };
                if cell(4) != 0 {
                    return Progress::Failed(Failed::Refused);
                }
                if !self.makes_entity {
                    return Progress::Done(0);
                }
                let entity = u128::from(cell(5)) | u128::from(cell(6)) << 64;
                return if entity == 0 {
                    Progress::Failed(Failed::Refused)
                } else {
                    Progress::Done(entity)
                };
            }
        }
        if self.frames >= MAX_FRAMES {
            // Held for good: releasing a running task corrupts the game's heap.
            self.finished = true;
            return Progress::Failed(Failed::TimedOut);
        }
        Progress::Waiting
    }
}

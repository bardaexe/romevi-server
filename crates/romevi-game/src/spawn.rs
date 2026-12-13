//! Making peds and vehicles of the framework's own: the other players' stand-ins.
//!
//! GTA VI has no `CREATE_PED`. Its scripts create an entity through an async native
//! (`VI_CREATE_PED_ASYNC`, `VI_CREATE_VEHICLE_ASYNC`) that returns a task; the entity is in the
//! task once the game finishes it, some frames later. Each call needs the calling script
//! program's token for the game's create task type, and the task must be held by a strong
//! handle until it is done, or the script runtime reclaims it. An early release corrupts the
//! game's heap, so a task that never finishes stays held (a small leak, at most once per
//! [`MAX_FRAMES`]).
//!
//! The recipe (cells, task types, the token's place, the strong-handle helpers and the task's
//! layout) is vicehook's, found for this build (MIT, Ethan Aldrich: `external/vicehook`,
//! `docs/SPAWNING.md` and `src/spawn.cpp`). Here every read goes through [`Image::read_into`]
//! and every call into the engine through [`crate::guard`], so a wrong guess fails the creation
//! instead of the game.
//!
//! None of this was tried in the game by ROME VI yet: see `docs/framework/README.md`.

use std::ffi::c_void;

use crate::image::Image;

/// Pins an object to a strong handle: `(holder, object)`.
const PIN: u64 = 0x381_A110;
/// Releases a strong handle: `(holder)`.
const UNPIN: u64 = 0x205_D410;
/// Task types, as the record hash at +0x10 of the program's type records.
const PED_TASK: u64 = 0x50C4_00F3_3D4A_0D55;
const VEHICLE_TASK: u64 = 0xB160_382E_3F59_FF92;
/// The natives that start a creation.
const CREATE_PED: (u64, u64) = (0x84FA_C91E_D5FE_7B56, 0x4BC_8CF0);
const CREATE_VEHICLE: (u64, u64) = (0xE964_9529_58DE_F7B3, 0x4A8_0260);
/// Frames a creation may take before it is given up.
pub const MAX_FRAMES: u32 = 300;
/// The task's status byte when it is done.
const DONE: u64 = 5;
/// TLS slots searched for the game's block.
const SLOTS: u64 = 128;
/// The game's script context in its TLS block, and the strong-handle table's context.
const BLOCK_SCRIPT: u64 = 0x1478;
const BLOCK_HANDLES: u64 = 0x1470;

/// Why a creation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failed {
    #[error("the game's script program could not be found on this thread")]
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
    /// The entity, as natives take it (two cells: low, high).
    Done(u128),
    Failed(Failed),
}

/// One creation in progress: its task, held until done.
pub struct Creation {
    /// The strong handle's holder, where the engine keeps it; boxed so it never moves.
    holder: Box<[u64; 4]>,
    frames: u32,
    finished: bool,
}

/// What a guarded call into the engine takes and gives.
#[repr(C)]
struct EngineCall {
    function: u64,
    first: u64,
    second: u64,
    result: u64,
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
unsafe fn call(function: u64, first: u64, second: u64) -> Option<u64> {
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

fn in_image(image: &Image, address: u64) -> bool {
    address >= image.base && address < image.base + image.size
}

/// This thread's TLS array (`gs:[0x58]`).
#[cfg(all(windows, target_arch = "x86_64"))]
fn tls_array() -> u64 {
    let array: u64;
    // SAFETY: reads this thread's TEB field; no memory is written.
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags));
    }
    array
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn tls_array() -> u64 {
    0
}

/// The game's TLS block and the script program its context runs, through `slot`.
///
/// # Safety
/// On the game's script thread, inside the framework's script scope.
unsafe fn program_via(image: &Image, slot: u64) -> Option<(u64, u64)> {
    let block = image.read_u64(tls_array().checked_add(slot * 8)?)?;
    let context = image.read_u64(block.checked_add(BLOCK_SCRIPT)?)?;
    let table = image.read_u64(context)?;
    let program_of = image.read_u64(table.checked_add(0x20)?)?;
    if !in_image(image, table) || !in_image(image, program_of) {
        return None;
    }
    // SAFETY: a method of the game's script context (its table and the method are in the
    // game's code), with the context as `this`; guarded.
    let program = unsafe { call(program_of, context, 0) }?;
    let count = image.read_u32(program.checked_add(0x144)?)?;
    let ranges = image.read_u64(program.checked_add(0x148)?)?;
    (count > 0 && image.read::<24>(ranges).is_some()).then_some((block, program))
}

/// Where the game's block is found, once known.
static SLOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// The game's TLS block and current script program.
///
/// # Safety
/// On the game's script thread, inside the framework's script scope.
unsafe fn program(image: &Image) -> Option<(u64, u64)> {
    use std::sync::atomic::Ordering;
    let known = SLOT.load(Ordering::Relaxed);
    if known < SLOTS {
        // SAFETY: the caller's promise.
        if let Some(found) = unsafe { program_via(image, known) } {
            return Some(found);
        }
    }
    (0..SLOTS).find_map(|slot| {
        // SAFETY: as above.
        let found = unsafe { program_via(image, slot) }?;
        SLOT.store(slot, Ordering::Relaxed);
        tracing::debug!("the game's TLS slot is {slot}");
        Some(found)
    })
}

/// The program's token for a task type: its type ranges are 24-byte entries
/// `{module, _, first token, end}` (count at +0x144, entries at +0x148); a module's 136-byte
/// type records are at `[module + 0x30]`, each with its type hash at +0x10.
pub fn token(image: &Image, program: u64, task_type: u64) -> Option<u32> {
    const RECORD: u64 = 136;
    const CHUNK: u32 = 4096;
    let count = image.read_u32(program + 0x144)?.min(64);
    let ranges = image.read_u64(program + 0x148)?;
    let mut records = vec![0u8; (RECORD * u64::from(CHUNK)) as usize];
    for index in 0..u64::from(count) {
        let Some(entry) = image.read::<24>(ranges + index * 24) else {
            continue;
        };
        let module = u64::from_le_bytes(entry[0..8].try_into().ok()?);
        let first = u32::from_le_bytes(entry[16..20].try_into().ok()?);
        let end = u32::from_le_bytes(entry[20..24].try_into().ok()?);
        let Some(table) = image.read_u64(module + 0x30) else {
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
fn find_type(records: &[u8], task_type: u64) -> Option<u32> {
    records
        .as_chunks::<136>()
        .0
        .iter()
        .position(|record| record[0x10..0x18] == task_type.to_le_bytes())
        .map(|k| k as u32)
}

/// Tokens found, by program and task type.
static TOKENS: std::sync::Mutex<Vec<(u64, u64, u32)>> = std::sync::Mutex::new(Vec::new());

fn cached_token(image: &Image, program: u64, task_type: u64) -> Option<u32> {
    let mut tokens = TOKENS.lock().ok()?;
    if let Some((_, _, token)) = tokens
        .iter()
        .find(|(p, t, _)| *p == program && *t == task_type)
    {
        return Some(*token);
    }
    let found = token(image, program, task_type)?;
    if tokens.len() == 16 {
        tokens.remove(0);
    }
    tokens.push((program, task_type, found));
    Some(found)
}

/// The cells `VI_CREATE_PED_ASYNC` takes, as the game's own calls give them: model, position,
/// heading (degrees), true, false, true, (unread), a per-call number (0 works), -15793149,
/// true, two cells (0, 0 work), the task type's token.
pub fn ped_cells(model: u64, position: [f32; 3], heading: f32, token: u32) -> [u64; 14] {
    let float = |value: f32| u64::from(value.to_bits());
    [
        model,
        float(position[0]) | float(position[1]) << 32,
        float(position[2]),
        float(heading),
        1,
        0,
        1,
        0,
        0,
        u64::from(-15_793_149i32 as u32),
        1,
        0,
        0,
        u64::from(token),
    ]
}

/// The cells `VI_CREATE_VEHICLE_ASYNC` takes: a 96-byte block as the game's own calls fill it
/// (model at +0x00, -1 at +0x1C, position at +0x20, heading at +0x30, flags 0x10100 at +0x38,
/// -1.0 at +0x54), then the cancel token (0) and the task type's token.
pub fn vehicle_cells(model: u64, position: [f32; 3], heading: f32, token: u32) -> [u64; 14] {
    let float = |value: f32| u64::from(value.to_bits());
    let mut cells = [0u64; 14];
    cells[0] = model;
    cells[3] = 0xFFFF_FFFF_0000_0000;
    cells[4] = float(position[0]) | float(position[1]) << 32;
    cells[5] = float(position[2]);
    cells[6] = float(heading);
    cells[7] = 0x10100;
    cells[10] = 0xBF80_0000_0000_0000;
    cells[13] = u64::from(token);
    cells
}

impl Creation {
    /// Start creating a ped of `model` at `position`, facing `heading` (degrees).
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

    unsafe fn start(
        image: &Image,
        (id, offset): (u64, u64),
        task_type: u64,
        cells: impl Fn(u32) -> [u64; 14],
    ) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        let (_, program) = unsafe { program(image) }.ok_or(Failed::NoProgram)?;
        let token = cached_token(image, program, task_type).ok_or(Failed::NoTaskType)?;
        // SAFETY: the caller's promise for the thread and scope; the cells are the native's
        // fourteen, none of them an address.
        let results = unsafe { crate::natives::invoke(image, id, offset, &cells(token)) }.map_err(
            |refused| match refused {
                crate::natives::Refused::Absent => Failed::Absent,
                crate::natives::Refused::Faulted(_) => Failed::Faulted,
            },
        )?;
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
        })
    }

    /// Where the strong handle points now (the runtime moves objects).
    unsafe fn task(&self, image: &Image) -> Option<u64> {
        // SAFETY: the caller's promise.
        let (block, _) = unsafe { program(image) }?;
        let context = image.read_u64(block + BLOCK_HANDLES)?;
        let slots = image.read_u64(context + 0x1610)?;
        let stride = image.read_u32(context + 0x161C)?;
        let handle = self.holder[0] as u32;
        let slot =
            image.read_u64(slots + u64::from((handle >> 4) & 0xFF_FFFF) * u64::from(stride))?;
        Some(slot & 0x00FF_FFFF_FFFF_FFFF)
    }

    /// Once a frame: whether the entity is there. Task layout: status byte at +0x12 (3
    /// running, 5 done), the error at +0x20 (0 when none), the entity at +0x28.
    ///
    /// # Safety
    /// As [`Creation::ped`].
    pub unsafe fn poll(&mut self, image: &Image) -> Progress {
        if self.finished {
            return Progress::Failed(Failed::TimedOut);
        }
        self.frames += 1;
        // SAFETY: the caller's promise.
        let task = unsafe { self.task(image) };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_are_laid_out_as_the_game_s_own_calls() {
        let ped = ped_cells(0x6B13_B6B4_3F95_9856, [1.0, 2.0, 3.0], 90.0, 77);
        assert_eq!(ped[0], 0x6B13_B6B4_3F95_9856);
        assert_eq!(
            ped[1],
            u64::from(1f32.to_bits()) | u64::from(2f32.to_bits()) << 32
        );
        assert_eq!(ped[3], u64::from(90f32.to_bits()));
        assert_eq!(ped[9], 0xFF0F_0403);
        assert_eq!(ped[13], 77);
        // The table agrees on fourteen cells.
        let table = romevi_session_cells("VI_CREATE_PED_ASYNC");
        assert_eq!(table, (CREATE_PED.0, CREATE_PED.1, 14));
        let vehicle = vehicle_cells(5, [1.0, 2.0, 3.0], 0.0, 9);
        assert_eq!((vehicle[0], vehicle[7], vehicle[13]), (5, 0x10100, 9));
        assert_eq!(
            romevi_session_cells("VI_CREATE_VEHICLE_ASYNC").0,
            CREATE_VEHICLE.0
        );
    }

    #[test]
    fn a_task_type_is_found_among_the_records() {
        let mut records = vec![0u8; 136 * 3];
        records[136 * 2 + 0x10..136 * 2 + 0x18].copy_from_slice(&PED_TASK.to_le_bytes());
        assert_eq!(find_type(&records, PED_TASK), Some(2));
        assert_eq!(find_type(&records, VEHICLE_TASK), None);
    }

    /// The hash, handler and cells the natives table has for `name`.
    fn romevi_session_cells(name: &str) -> (u64, u64, usize) {
        let table = include_str!("../../romevi-session/data/natives.tsv");
        let line = table
            .lines()
            .find(|line| line.split('\t').nth(3) == Some(name))
            .expect("in the table");
        let fields: Vec<&str> = line.split('\t').collect();
        let cells = fields[6]
            .split(',')
            .map(|parameter| match parameter.rsplit(':').next() {
                Some("Vector3" | "Entity") => 2,
                _ => 1,
            })
            .sum();
        (
            u64::from_str_radix(fields[0], 16).unwrap(),
            u64::from_str_radix(fields[1], 16).unwrap(),
            cells,
        )
    }
}

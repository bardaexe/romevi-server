//! Making peds, vehicles and objects of the framework's own (the other players' stand-ins, the
//! shared world's copies), giving a ped a weapon, and the block the game's one animation native
//! takes ([`ScriptedAnim`]).
//!
//! GTA VI has no `CREATE_PED`, `CREATE_OBJECT` that gives an object, or `GIVE_WEAPON_TO_PED`.
//! Its scripts create an entity through an async native (`VI_CREATE_PED_ASYNC`,
//! `VI_CREATE_VEHICLE_ASYNC`, `VI_CREATE_OBJECT_ASYNC`), and give an item through
//! `VI_GIVE_ITEM_TO_PED_ASYNC`, each of which returns a task; the entity is in the task once the
//! game finishes it, some frames later (a give has none). Each call needs the calling script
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
const OBJECT_TASK: u64 = 0x5A67_CA80_1EB4_3EC7;
const GIVE_TASK: u64 = 0x8DD8_5191_8FCD_CCA4;
/// The natives that start a creation or a give: (hash, handler).
const CREATE_PED: (u64, u64) = (0x84FA_C91E_D5FE_7B56, 0x4BC_8CF0);
const CREATE_VEHICLE: (u64, u64) = (0xE964_9529_58DE_F7B3, 0x4A8_0260);
/// `VI_CREATE_OBJECT_ASYNC` (also named `CREATE_OBJECT_NO_OFFSET`).
const CREATE_OBJECT: (u64, u64) = (0xB5D9_3148_0F97_5EE7, 0x4C1_29C0);
/// `VI_GIVE_ITEM_TO_PED_ASYNC`.
const GIVE_ITEM: (u64, u64) = (0xF6B9_0B9A_3B4F_8493, 0x4A8_7F20);
/// The reason a give names: `joaat("Default")`, as the game's own weapon cheats give.
pub const GIVE_REASON: u32 = 0xE4DF_46D5;
/// A give's mode: the ped's usual quantity of the item (1 would be exactly the amount).
const GIVE_USUAL_QUANTITY: u32 = 2;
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
    /// The entity, as natives take it (two cells: low, high); 0 for a give, which makes none.
    Done(u128),
    Failed(Failed),
}

/// One creation (or give) in progress: its task, held until done.
pub struct Creation {
    /// The strong handle's holder, where the engine keeps it; boxed so it never moves.
    holder: Box<[u64; 4]>,
    frames: u32,
    finished: bool,
    /// Whether the task makes an entity (a give does not).
    makes_entity: bool,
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

/// The cells `VI_CREATE_OBJECT_ASYNC` takes, as the game's own calls give them (vicehook's
/// `spawnObject`, which made objects in the game): the model key, the position, false, true,
/// (unread), false, false, 0, the cancel token (0) and the task type's token.
pub fn object_cells(model: u64, position: [f32; 3], token: u32) -> [u64; 11] {
    let float = |value: f32| u64::from(value.to_bits());
    [
        model,
        float(position[0]) | float(position[1]) << 32,
        float(position[2]),
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        u64::from(token),
    ]
}

/// The 48-byte request `VI_GIVE_ITEM_TO_PED_ASYNC` takes in its cells 2 to 7, as dwords, for
/// giving `item` (the 32-bit hash of an upper-case `WEAPONSPEC_` name for a weapon):
/// `+0x00`-`+0x0F` not read; `+0x10` the item key; `+0x14` a preset key used instead (0);
/// `+0x18` the mode (2, the usual quantity); `+0x1C` the amount (-1); `+0x20` an option (0);
/// `+0x24` the reason ([`GIVE_REASON`]); `+0x28` 0, 1 or 2 (0); `+0x2C` an option (0). This is
/// how the game's own weapon cheats fill it, and vicehook's `giveWeapon`, which gave weapons in
/// the game.
pub fn give_request(item: u32) -> [u32; 12] {
    let mut request = [0u32; 12];
    request[4] = item;
    request[6] = GIVE_USUAL_QUANTITY;
    request[7] = u32::MAX;
    request[9] = GIVE_REASON;
    request
}

/// The cells `VI_GIVE_ITEM_TO_PED_ASYNC` takes: the ped (two cells), [`give_request`] (six),
/// the cancel token (0) and the give task type's token.
pub fn give_cells(ped: u128, item: u32, token: u32) -> [u64; 10] {
    let request = give_request(item);
    let mut cells = [0u64; 10];
    cells[0] = ped as u64;
    cells[1] = (ped >> 64) as u64;
    for (cell, pair) in cells[2..8].iter_mut().zip(request.as_chunks::<2>().0) {
        *cell = u64::from(pair[0]) | u64::from(pair[1]) << 32;
    }
    cells[9] = u64::from(token);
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

    unsafe fn start<const N: usize>(
        image: &Image,
        (id, offset): (u64, u64),
        task_type: u64,
        cells: impl Fn(u32) -> [u64; N],
    ) -> Result<Self, Failed> {
        // SAFETY: the caller's promise.
        let (_, program) = unsafe { program(image) }.ok_or(Failed::NoProgram)?;
        let token = cached_token(image, program, task_type).ok_or(Failed::NoTaskType)?;
        // SAFETY: the caller's promise for the thread and scope; the cells are the native's,
        // none of them an address.
        let results = unsafe { crate::natives::invoke_cells(image, id, offset, &cells(token)) }
            .map_err(|refused| match refused {
                crate::natives::Refused::Absent => Failed::Absent,
                crate::natives::Refused::Faulted(_) => Failed::Faulted,
            })?;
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

/// `PLAY_ENTITY_SCRIPTED_ANIM`'s script task id, as `GET_SCRIPT_TASK_STATUS` takes it; a
/// secondary animation ([`ai_flags::SECONDARY`]) is [`SECONDARY_ANIM_TASK`].
pub const SCRIPTED_ANIM_TASK: i32 = 0x97;
pub const SECONDARY_ANIM_TASK: i32 = 0x98;

/// Bits of an animation's flags (the game's `eAnimFlags`, bit numbers from its reflection
/// data). Bit 0 is copied to the task's looping flag.
pub mod anim_flags {
    pub const LOOPING: u64 = 1 << 0;
    pub const HOLD_LAST_FRAME: u64 = 1 << 1;
    pub const NOT_INTERRUPTABLE: u64 = 1 << 2;
    pub const ADDITIVE: u64 = 1 << 3;
    pub const EXTRACT_INITIAL_OFFSET: u64 = 1 << 4;
    pub const TAG_SYNC_IN: u64 = 1 << 5;
    pub const TAG_SYNC_OUT: u64 = 1 << 6;
    pub const TAG_SYNC_CONTINUOUS: u64 = 1 << 7;
    pub const USE_MOVER_EXTRACTION: u64 = 1 << 8;
}

/// Bits of an animation task's AI flags (`eTaskAnimationAiFlags`). With bit 0 the native gives
/// the task as the ped's secondary one.
pub mod ai_flags {
    pub const SECONDARY: u64 = 1 << 0;
    pub const ABORT_ON_PED_MOVEMENT: u64 = 1 << 1;
    pub const EXIT_AFTER_INTERRUPTED: u64 = 1 << 2;
    pub const FORCE_START: u64 = 1 << 3;
    pub const DONT_EXIT_ON_DEATH: u64 = 1 << 5;
}

/// Bits of an animation task's physics flags (`eTaskAnimationPhysicsControlFlags`).
pub mod physics_flags {
    pub const OVERRIDE_PHYSICS: u32 = 1 << 0;
    pub const ACTIVATE_RAGDOLL_ON_COLLISION: u32 = 1 << 4;
}

/// The four flag sets an animation takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnimFlags {
    pub anim: u64,
    pub ai: u64,
    pub ik: u64,
    pub physics: u32,
}

impl AnimFlags {
    /// GTA V's `TASK_PLAY_ANIM` flags (FiveM's, as resources give them) in this game's sets.
    /// Those without a counterpart of the same name are dropped: upper body (16, a bone filter
    /// here), reposition and reorient when finished (4, 64), no collision (512), no gravity
    /// (2048), kinematic physics (262144), hiding the weapon (1048576), a dead pose (2097152).
    pub fn from_gta5(flags: u32) -> Self {
        const ANIM: [(u32, u64); 9] = [
            (1, anim_flags::LOOPING),
            (2, anim_flags::HOLD_LAST_FRAME),
            (8, anim_flags::NOT_INTERRUPTABLE),
            (256, anim_flags::ADDITIVE),
            (4096, anim_flags::EXTRACT_INITIAL_OFFSET),
            (16_384, anim_flags::TAG_SYNC_IN),
            (32_768, anim_flags::TAG_SYNC_OUT),
            (65_536, anim_flags::TAG_SYNC_CONTINUOUS),
            (524_288, anim_flags::USE_MOVER_EXTRACTION),
        ];
        const AI: [(u32, u64); 5] = [
            (32, ai_flags::SECONDARY),
            (128, ai_flags::ABORT_ON_PED_MOVEMENT),
            (8192, ai_flags::EXIT_AFTER_INTERRUPTED),
            (131_072, ai_flags::FORCE_START),
            (8_388_608, ai_flags::DONT_EXIT_ON_DEATH),
        ];
        const PHYSICS: [(u32, u32); 2] = [
            (1024, physics_flags::OVERRIDE_PHYSICS),
            (4_194_304, physics_flags::ACTIVATE_RAGDOLL_ON_COLLISION),
        ];
        let set = |table: &[(u32, u64)]| {
            table
                .iter()
                .filter(|(bit, _)| flags & bit != 0)
                .fold(0, |all, (_, ours)| all | ours)
        };
        Self {
            anim: set(&ANIM),
            ai: set(&AI),
            ik: 0,
            physics: PHYSICS
                .iter()
                .filter(|(bit, _)| flags & bit != 0)
                .fold(0, |all, (_, ours)| all | ours),
        }
    }
}

/// Where each field of [`ScriptedAnim`] is, from its start. The native reads the fields from
/// `+0x08`; `+0x00` is not read (a script's struct header).
pub mod anim_field {
    /// The clip dictionary's 32-bit hash; nothing of the clip is taken when it is 0. The task
    /// looks it up among the loaded dictionaries.
    pub const DICTIONARY: usize = 0x08;
    /// The clip's 32-bit hash, beside the dictionary as in the game's clip references.
    pub const CLIP: usize = 0x0C;
    /// Two floats and a third copied with the clip (engine defaults 0, 1 and 1; the third is
    /// likely the rate).
    pub const PHASE: usize = 0x10;
    pub const WEIGHT: usize = 0x14;
    pub const RATE: usize = 0x18;
    /// A dword taken only when not 0.
    pub const OPTION: usize = 0x1C;
    /// Blend in and out (engine default 8 each).
    pub const BLEND_IN: usize = 0x20;
    pub const BLEND_OUT: usize = 0x24;
    /// A dword kept with the second clip ([`SECOND_CLIP`]).
    pub const SECOND_CLIP_OPTION: usize = 0x28;
    /// Eight bytes, 0 by default.
    pub const EXTRA: usize = 0x2C;
    /// `eTaskAnimationPhysicsControlFlags` (32 bits); bit 0 makes the native act on the ped's
    /// physics first.
    pub const PHYSICS_FLAGS: usize = 0x34;
    /// `eAnimFlags` (64 bits); bit 0 sets the task's looping flag.
    pub const ANIM_FLAGS: usize = 0x38;
    /// `eTaskAnimationAiFlags` (64 bits); bit 0 makes it the secondary task.
    pub const AI_FLAGS: usize = 0x40;
    /// `eIkControlFlags` (64 bits); bits 0, 15 and 16 go to the task's IK settings.
    pub const IK_FLAGS: usize = 0x48;
    /// A third blend (engine default 8).
    pub const BLEND_THIRD: usize = 0x50;
    /// A dword taken only when not 0.
    pub const OPTION_2: usize = 0x54;
    /// A place and a rotation (16 bytes each; the clip's copy reads the rotation as degrees);
    /// a place of 0 is none.
    pub const POSITION: usize = 0x58;
    pub const ROTATION: usize = 0x68;
    /// A second clip of the same dictionary (0: none) and eight bytes taken with it.
    pub const SECOND_CLIP: usize = 0x78;
    pub const SECOND_CLIP_EXTRA: usize = 0x7C;
    /// A byte; the task keeps its opposite.
    pub const LAST: usize = 0x88;
}

/// The block `PLAY_ENTITY_SCRIPTED_ANIM(entity, &block)` takes, laid out from the native's
/// reads (`+0x44C15B0` → `+0x44F2930` → the task's constructor `+0x4A4E870`). Fields the
/// framework does not set hold the values the engine would keep when not given; see
/// `docs/design/NATIVES-TRACED.md` for what each field does and how sure that is.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptedAnim(pub [u8; Self::SIZE]);

impl ScriptedAnim {
    pub const SIZE: usize = 0x90;
    /// The engine's blend default.
    pub const BLEND: f32 = 8.0;

    /// Play `clip` of `dictionary` (their 32-bit hashes) with `flags`, from where the entity is.
    pub fn new(dictionary: u32, clip: u32, flags: AnimFlags) -> Self {
        let mut block = Self([0; Self::SIZE]);
        block.put(anim_field::DICTIONARY, &dictionary.to_le_bytes());
        block.put(anim_field::CLIP, &clip.to_le_bytes());
        block.put(anim_field::PHASE, &0f32.to_le_bytes());
        block.put(anim_field::WEIGHT, &1f32.to_le_bytes());
        block.put(anim_field::RATE, &1f32.to_le_bytes());
        block.put(anim_field::BLEND_IN, &Self::BLEND.to_le_bytes());
        block.put(anim_field::BLEND_OUT, &Self::BLEND.to_le_bytes());
        block.put(anim_field::BLEND_THIRD, &Self::BLEND.to_le_bytes());
        block.put(anim_field::PHYSICS_FLAGS, &flags.physics.to_le_bytes());
        block.put(anim_field::ANIM_FLAGS, &flags.anim.to_le_bytes());
        block.put(anim_field::AI_FLAGS, &flags.ai.to_le_bytes());
        block.put(anim_field::IK_FLAGS, &flags.ik.to_le_bytes());
        block
    }

    fn put(&mut self, at: usize, bytes: &[u8]) {
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// Whether it plays as the secondary task (`GET_SCRIPT_TASK_STATUS` id 0x98, not 0x97).
    pub fn secondary(&self) -> bool {
        self.0[anim_field::AI_FLAGS] & 1 != 0
    }

    /// The script task id its end shows under.
    pub fn task_id(&self) -> i32 {
        if self.secondary() {
            SECONDARY_ANIM_TASK
        } else {
            SCRIPTED_ANIM_TASK
        }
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

    /// The game's name hash, as `romevi_session::natives::joaat` has it.
    fn joaat(text: &str) -> u32 {
        let mut hash = 0u32;
        for byte in text.bytes() {
            hash = hash.wrapping_add(u32::from(byte.to_ascii_lowercase()));
            hash = hash.wrapping_add(hash << 10);
            hash ^= hash >> 6;
        }
        hash = hash.wrapping_add(hash << 3);
        hash ^= hash >> 11;
        hash.wrapping_add(hash << 15)
    }

    #[test]
    fn an_object_is_asked_for_as_the_game_s_own_calls_do() {
        let cells = object_cells(0x69A9_0EE1_8852_48A2, [1.0, 2.0, 3.0], 1443);
        assert_eq!(
            cells,
            [
                0x69A9_0EE1_8852_48A2,
                u64::from(1f32.to_bits()) | u64::from(2f32.to_bits()) << 32,
                u64::from(3f32.to_bits()),
                0,
                1,
                0,
                0,
                0,
                0,
                0,
                1443
            ]
        );
        assert_eq!(
            romevi_session_cells("VI_CREATE_OBJECT_ASYNC"),
            (CREATE_OBJECT.0, CREATE_OBJECT.1, 11)
        );
    }

    #[test]
    fn a_give_is_the_ped_a_48_byte_request_and_two_tokens() {
        assert_eq!(GIVE_REASON, joaat("Default"));
        let pistol = joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT");
        assert_eq!(pistol, 0x6370_1876);
        let request = give_request(pistol);
        assert_eq!(
            request,
            [0, 0, 0, 0, pistol, 0, 2, u32::MAX, 0, GIVE_REASON, 0, 0]
        );
        let ped = 0x1111_2222_3333_4444_5555_6666_7777_8888u128;
        let cells = give_cells(ped, pistol, 2244);
        assert_eq!(cells[0], 0x5555_6666_7777_8888);
        assert_eq!(cells[1], 0x1111_2222_3333_4444);
        assert_eq!(cells[2..4], [0, 0]);
        // +0x10 key, +0x14 preset; +0x18 mode, +0x1C amount; +0x20, +0x24 reason.
        assert_eq!(cells[4], u64::from(pistol));
        assert_eq!(cells[5], 2 | 0xFFFF_FFFF << 32);
        assert_eq!(cells[6], u64::from(GIVE_REASON) << 32);
        assert_eq!(cells[7], 0);
        assert_eq!((cells[8], cells[9]), (0, 2244));
        assert_eq!(
            romevi_session_cells("VI_GIVE_ITEM_TO_PED_ASYNC"),
            (GIVE_ITEM.0, GIVE_ITEM.1, 10)
        );
    }

    #[test]
    fn the_animation_block_is_laid_out_as_the_native_reads_it() {
        assert_eq!(std::mem::size_of::<ScriptedAnim>(), 0x90);
        assert_eq!(std::mem::align_of::<ScriptedAnim>(), 16);
        let flags = AnimFlags {
            anim: anim_flags::LOOPING,
            ai: 0,
            ik: 1 << 15,
            physics: physics_flags::OVERRIDE_PHYSICS,
        };
        let block = ScriptedAnim::new(joaat("dict"), joaat("clip"), flags);
        let dword = |at: usize| u32::from_le_bytes(block.0[at..at + 4].try_into().unwrap());
        let qword = |at: usize| u64::from_le_bytes(block.0[at..at + 8].try_into().unwrap());
        let float = |at: usize| f32::from_bits(dword(at));
        // The handler hands the task constructor `block + 8`; these are its reads.
        let read = |field: usize| field - 8;
        assert_eq!(read(anim_field::DICTIONARY), 0x00);
        assert_eq!(read(anim_field::CLIP), 0x04);
        assert_eq!(read(anim_field::RATE), 0x10);
        assert_eq!(read(anim_field::BLEND_IN), 0x18);
        assert_eq!(read(anim_field::PHYSICS_FLAGS), 0x2C);
        assert_eq!(read(anim_field::ANIM_FLAGS), 0x30);
        assert_eq!(read(anim_field::AI_FLAGS), 0x38);
        assert_eq!(read(anim_field::IK_FLAGS), 0x40);
        assert_eq!(read(anim_field::BLEND_THIRD), 0x48);
        assert_eq!(read(anim_field::POSITION), 0x50);
        assert_eq!(read(anim_field::ROTATION), 0x60);
        assert_eq!(read(anim_field::SECOND_CLIP), 0x70);
        assert_eq!(read(anim_field::LAST), 0x80);
        // The worker reads the secondary and physics bits at +0x40 and +0x34 of the block.
        assert_eq!(anim_field::AI_FLAGS, 0x40);
        assert_eq!(anim_field::PHYSICS_FLAGS, 0x34);
        assert_eq!(qword(0), 0);
        assert_eq!(dword(anim_field::DICTIONARY), joaat("dict"));
        assert_eq!(dword(anim_field::CLIP), joaat("clip"));
        assert_eq!(
            [
                float(anim_field::PHASE),
                float(anim_field::WEIGHT),
                float(anim_field::RATE)
            ],
            [0.0, 1.0, 1.0]
        );
        assert_eq!(dword(anim_field::OPTION), 0);
        for blend in [
            anim_field::BLEND_IN,
            anim_field::BLEND_OUT,
            anim_field::BLEND_THIRD,
        ] {
            assert_eq!(float(blend), 8.0);
        }
        assert_eq!(dword(anim_field::PHYSICS_FLAGS), 1);
        assert_eq!(qword(anim_field::ANIM_FLAGS), 1);
        assert_eq!(qword(anim_field::AI_FLAGS), 0);
        assert_eq!(qword(anim_field::IK_FLAGS), 1 << 15);
        assert!(block.0[anim_field::POSITION..].iter().all(|b| *b == 0));
        assert_eq!(block.task_id(), SCRIPTED_ANIM_TASK);
        let secondary = ScriptedAnim::new(1, 2, AnimFlags::from_gta5(32));
        assert!(secondary.secondary());
        assert_eq!(secondary.task_id(), SECONDARY_ANIM_TASK);
        // The table takes the entity and one pointer.
        assert_eq!(romevi_session_cells("PLAY_ENTITY_SCRIPTED_ANIM").2, 3);
    }

    #[test]
    fn gta5_animation_flags_become_this_game_s_sets() {
        assert_eq!(AnimFlags::from_gta5(0), AnimFlags::default());
        let all = AnimFlags::from_gta5(1 | 2 | 8 | 16 | 32 | 128 | 1024);
        assert_eq!(
            all.anim,
            anim_flags::LOOPING | anim_flags::HOLD_LAST_FRAME | anim_flags::NOT_INTERRUPTABLE
        );
        assert_eq!(
            all.ai,
            ai_flags::SECONDARY | ai_flags::ABORT_ON_PED_MOVEMENT
        );
        assert_eq!(all.physics, physics_flags::OVERRIDE_PHYSICS);
        assert_eq!(all.ik, 0);
        assert_eq!(
            AnimFlags::from_gta5(16),
            AnimFlags::default(),
            "upper body is a filter here"
        );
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
                Some("Vector3" | "Entity" | "Ped" | "Vehicle" | "Object") => 2,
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

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own script thread.
//!
//! Natives only work on a script thread, inside that thread's scope. The framework starts its own
//! instance of a game script that is always running, raises it to priority 100, and enters its
//! scope once per frame to run every feature's tick. Each step checks the game did what it
//! should: a mismatch stops the ticks instead of guessing.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::image::Image;
use crate::natives::{self, Verified};

/// `1` while the game is in the part of a frame that runs its scripts, once it has booted. From any other
/// thread it reads 0 nearly always (seen in the game: 1 in about 3 of 10,000 reads of a running story).
const GAME_READY: u64 = 0x98C_1938;
/// The script factory slot, and the synchronous factory it must hold: the only one the framework's
/// script start is safe with.
const SCRIPT_FACTORY_SLOT: u64 = 0x6C3_2278;
const SCRIPT_FACTORY: u64 = 0x29D_E990;
/// The game's script threads, as its own id -> thread lookup ([`LOOKUP_THREAD`]) finds them: an
/// open-addressed table of `{u32 id, u32, u64 thread}` entries (id 0: empty), its size a power
/// of two. Read in the running game; the thread count and array once used here
/// (`+0x9DF7260`, `+0x9DF7258`) were not the list.
const THREAD_TABLE_SIZE: u64 = 0x98C_1840;
const THREAD_TABLE: u64 = 0x98C_1848;
const MAX_TABLE: u32 = 0x1000;
/// An entry of the thread table: 16 bytes, the thread's id (u32) first and the thread's
/// address (u64) at 8.
const TABLE_ENTRY: usize = 16;
const TABLE_THREAD: usize = 8;
/// The threads [`list_report`] describes.
const SHOWN_IN_REPORT: usize = 6;
/// The room given to the game's scope entry for what it restores: 128 bytes it uses, and more
/// to spare.
const SCOPE_SAVE_BYTES: usize = 176;
/// Every script thread of a game script program (the story, its missions, the framework's own)
/// starts with this vtable: [`Kind::Program`].
const THREAD_VTABLE: u64 = 0x630_8290;
/// The other kind of script thread the game runs (most of the 30 running in the prologue): the
/// per-entity animation scripts, [`Kind::Animation`].
const THREAD_VTABLE_2: u64 = 0x655_EFE0;
/// Game functions: thread id -> thread, current thread id, enter and leave a thread's scope.
const LOOKUP_THREAD: u64 = 0x4F6_1F30;
const CURRENT_THREAD_ID: u64 = 0x4F6_1F00;
const ENTER_SCOPE: u64 = 0x6_6080;
const LEAVE_SCOPE: u64 = 0x6_5FD0;

/// The game script the framework runs a copy of, and the state it is in while running.
pub const HOST_SCRIPT_HASH: u32 = 0x5B5E_EFFE;
const HOST_RUNNING: u32 = 2;
/// What the framework's copy must report once set up.
pub const OWNED_STATE: u32 = 1;
pub const OWNED_PRIORITY: u32 = 100;

/// The natives the owner needs before it can start.
pub const REQUIRED: [usize; 3] = [
    natives::START_SCRIPT,
    natives::SET_THREAD_PRIORITY,
    natives::TERMINATE_THREAD,
];

/// Where the fields this module reads sit in a script thread.
pub(crate) mod field {
    /// The script program the thread runs: its type ranges at `+0x144` (count) and `+0x148`.
    /// The game binds a thread to a worker's script context with it (`+0x4F67770` copies it to
    /// the context's `+0x20`); read in the dump, it is the program object of the thread's script.
    pub const PROGRAM: usize = 0x270;
    pub const HASH: usize = 0x2B8;
    /// The key of the entry it was started at (the thread's start, `+0x1C18340`, copies it there
    /// from the start's descriptor); 0 for a program with one entry, as `story000`.
    pub const ENTRY: usize = 0x2E8;
    pub const STATE: usize = 0x344;
    pub const ID: usize = 0x348;
    pub const PRIORITY: usize = 0x34C;
    /// Bytes to read to cover them all.
    pub const SPAN: usize = 0x350;
}

/// Which of the game's two kinds of script thread a thread is (by its vtable).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A thread of a script program: the story, a mission, a shop, the framework's own.
    Program,
    /// A per-entity animation script: no part of the story.
    Animation,
}

/// What the game reports about one script thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thread {
    pub address: u64,
    pub kind: Kind,
    pub id: u32,
    pub hash: u32,
    pub state: u32,
    pub priority: u32,
    /// The key of the entry it was started at ([`field::ENTRY`]).
    pub entry: u64,
    /// The script program it runs ([`field::PROGRAM`]); 0 while it has none.
    pub program: u64,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the game is still starting")]
    NotReady,
    #[error("the script natives the framework needs are missing: {0:?}")]
    Natives(Vec<usize>),
    #[error("the game's script factory is not the one the framework supports")]
    Factory,
    #[error("the game script the framework runs beside is not running")]
    NoHost,
    #[error("the game refused to start the framework's script")]
    Start,
    #[error("the framework's script did not take priority {OWNED_PRIORITY}")]
    Priority,
    #[error("the framework's script thread is gone")]
    Lost,
    #[error("the game did not enter or restore a script scope as expected")]
    Scope,
}

/// Decode the fields of a thread from its first [`field::SPAN`] bytes.
pub fn decode(image_base: u64, address: u64, block: &[u8]) -> Option<Thread> {
    if block.len() < field::SPAN {
        return None;
    }
    let u32_at = |at: usize| u32::from_le_bytes(block[at..at + 4].try_into().expect("4 bytes"));
    let u64_at = |at: usize| u64::from_le_bytes(block[at..at + 8].try_into().expect("8 bytes"));
    let kind = match u64_at(0).checked_sub(image_base) {
        Some(THREAD_VTABLE) => Kind::Program,
        Some(THREAD_VTABLE_2) => Kind::Animation,
        _ => return None,
    };
    Some(Thread {
        address,
        kind,
        id: u32_at(field::ID),
        hash: u32_at(field::HASH),
        state: u32::from(block[field::STATE]),
        priority: u32_at(field::PRIORITY),
        entry: u64_at(field::ENTRY),
        program: u64_at(field::PROGRAM),
    })
}

/// Read the thread at `address`.
pub fn thread_at(image: &Image, address: u64) -> Option<Thread> {
    if address < crate::image::LOWEST_ADDRESS {
        return None;
    }
    let mut block = [0u8; field::SPAN];
    image
        .read_into(address, &mut block)
        .then(|| decode(image.base, address, &block))
        .flatten()
}

/// Every script thread the game is running: the entries of its thread table.
pub fn threads(image: &Image) -> Vec<Thread> {
    let (Some(size), Some(table)) = (
        image.read_u32(image.at(THREAD_TABLE_SIZE)),
        image.read_u64(image.at(THREAD_TABLE)),
    ) else {
        return Vec::new();
    };
    if size == 0 || size > MAX_TABLE || !size.is_power_of_two() {
        return Vec::new();
    }
    let mut entries = vec![0u8; size as usize * TABLE_ENTRY];
    if !image.read_into(table, &mut entries) {
        return Vec::new();
    }
    entries
        .as_chunks::<TABLE_ENTRY>()
        .0
        .iter()
        .filter_map(|entry| {
            let id = u32::from_le_bytes(entry[..4].try_into().expect("4 bytes"));
            let address = u64::from_le_bytes(
                entry[TABLE_THREAD..TABLE_ENTRY]
                    .try_into()
                    .expect("8 bytes"),
            );
            (id != 0).then(|| thread_at(image, address)).flatten()
        })
        .filter(|thread| thread.id != 0)
        .collect()
}

/// What the thread table holds as read, for the log when [`threads`] finds none.
pub fn list_report(image: &Image) -> String {
    let size = image.read_u32(image.at(THREAD_TABLE_SIZE));
    let table = image.read_u64(image.at(THREAD_TABLE));
    let mut report = format!(
        "table size at +{THREAD_TABLE_SIZE:#x}: {size:?}; entries at +{THREAD_TABLE:#x}: \
         {table:#x?}; vtables expected +{THREAD_VTABLE:#x}, +{THREAD_VTABLE_2:#x}"
    );
    let (Some(size), Some(table)) = (size, table) else {
        return report;
    };
    let mut shown = 0;
    for i in 0..u64::from(size.min(MAX_TABLE)) {
        if shown == SHOWN_IN_REPORT {
            break;
        }
        let id = image.read_u32(table + i * TABLE_ENTRY as u64);
        if id.is_none_or(|id| id == 0) {
            continue;
        }
        shown += 1;
        let thread = image.read_u64(table + i * TABLE_ENTRY as u64 + TABLE_THREAD as u64);
        let first = thread.and_then(|address| image.read_u64(address));
        let relative = first
            .filter(|word| *word >= image.base && *word < image.base + image.size)
            .map(|word| format!("+{:#x}", word - image.base));
        report.push_str(&format!(
            "; id {id:?} at {thread:#x?} -> {}",
            relative.unwrap_or_else(|| format!("{first:#x?}"))
        ));
    }
    report
}

/// The running game script the framework starts its copy from.
pub fn host(image: &Image) -> Option<Thread> {
    threads(image)
        .into_iter()
        .find(|t| t.hash == HOST_SCRIPT_HASH && t.state == HOST_RUNNING && t.program != 0)
}

/// Whether the game uses the script factory the framework supports: true from its start on, whichever
/// thread asks.
pub fn factory_known(image: &Image) -> bool {
    signs(image).factory()
}

/// What the game's memory says of its scripts.
#[derive(Clone, Copy, Debug)]
struct Signs {
    /// [`GAME_READY`] as it reads now.
    flag: Option<u32>,
    /// The factory in use, and the one the framework knows.
    in_use: Option<u64>,
    known: u64,
}

fn signs(image: &Image) -> Signs {
    Signs {
        flag: image.read_u32(image.at(GAME_READY)),
        in_use: image.read_u64(image.at(SCRIPT_FACTORY_SLOT)),
        known: image.at(SCRIPT_FACTORY),
    }
}

impl Signs {
    fn factory(self) -> bool {
        self.in_use == Some(self.known)
    }

    fn ready(self) -> Result<(), Error> {
        if self.flag != Some(1) {
            return Err(Error::NotReady);
        }
        if !self.factory() {
            return Err(Error::Factory);
        }
        Ok(())
    }
}

/// Whether the game has booted and uses the script factory the framework supports. Only on the thread that
/// runs the game's scripts, inside a frame; another thread asks [`factory_known`].
pub fn game_ready(image: &Image) -> Result<(), Error> {
    signs(image).ready()
}

/// The thread with `id`, through the game's own lookup.
///
/// # Safety
/// On the thread that runs the game's scripts this frame (from the frame driver), after
/// [`game_ready`].
pub unsafe fn lookup(image: &Image, id: u32) -> Option<Thread> {
    // SAFETY: the game's id -> thread lookup; it takes any id and returns null when unknown.
    let lookup: unsafe extern "C" fn(u32) -> u64 =
        unsafe { std::mem::transmute(image.at(LOOKUP_THREAD) as usize) };
    let address = unsafe { lookup(id) };
    thread_at(image, address).filter(|t| t.id == id)
}

/// `_REQUEST_THREAD_EXIT(thread id)`: its id and handler. It only sets the thread's exit request
/// (thread `+0x3A8 = 3`, through the worker at `+0x44815E0`), which the game's scripts poll with
/// `IS_THREAD_EXIT_REQUESTED`: the game's own way to ask a script to leave and clean up.
pub const REQUEST_EXIT: natives::Native = natives::Native {
    id: 0xA852_9B93_821B_9BCE,
    offset: 0x446_1290,
};

/// Ask thread `id` to exit, the game's way ([`REQUEST_EXIT`]): the thread ends itself when its
/// script next looks.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`).
pub unsafe fn request_exit(image: &Image, id: u32) -> Result<(), natives::Refused> {
    // SAFETY: the caller's promise; the native takes one cell, a thread id, and no address.
    unsafe {
        natives::invoke_cells(
            image,
            REQUEST_EXIT.id,
            REQUEST_EXIT.offset,
            &[u64::from(id)],
        )
    }
    .map(|_| ())
}

/// The id of the thread whose scope the game is in.
///
/// # Safety
/// As [`lookup`].
unsafe fn current_id(image: &Image) -> u32 {
    let current: unsafe extern "C" fn(*mut u32) =
        unsafe { std::mem::transmute(image.at(CURRENT_THREAD_ID) as usize) };
    let mut id = 0u32;
    unsafe { current(&mut id) };
    id
}

/// The script thread whose scope [`within`] is running its body in now; 0 outside. The process's,
/// not an OS thread's: the frame driver may run on another worker thread each frame, and the
/// ticks never overlap.
static SCOPED: AtomicU64 = AtomicU64::new(0);

/// The address of the script thread whose scope the framework is in now ([`within`]).
pub fn scoped() -> Option<u64> {
    Some(SCOPED.load(Ordering::Acquire)).filter(|&thread| thread != 0)
}

/// Run `body` inside `thread`'s scope: enter, check the game switched to it, run, leave, and check
/// the game restored the scope it was in before. `body` only runs if the switch happened.
///
/// # Safety
/// On the thread that runs the game's scripts this frame (from the frame driver), after
/// [`game_ready`], with `thread` freshly read.
pub unsafe fn within<R>(
    image: &Image,
    thread: &Thread,
    body: impl FnOnce() -> R,
) -> Result<R, Error> {
    let enter: unsafe extern "C" fn(u64, u64, *mut u8, u8, u32) =
        unsafe { std::mem::transmute(image.at(ENTER_SCOPE) as usize) };
    let leave: unsafe extern "C" fn(*mut u8) =
        unsafe { std::mem::transmute(image.at(LEAVE_SCOPE) as usize) };
    // The game keeps what it needs to restore in here; 128 bytes, zeroed, with room to spare.
    let mut saved = [0u8; SCOPE_SAVE_BYTES];
    let before = unsafe { current_id(image) };
    unsafe { enter(thread.address, 0, saved.as_mut_ptr(), 1, 0) };
    let entered = unsafe { current_id(image) } == thread.id;
    let result = entered.then(|| {
        let outer = SCOPED.swap(thread.address, Ordering::AcqRel);
        // A panic is held until the game's scope is left: the frame driver runs the tick again
        // next frame, which needs the game's scope as it was.
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
        SCOPED.store(outer, Ordering::Release);
        ended
    });
    unsafe { leave(saved.as_mut_ptr()) };
    // The scope is left: the panic goes on to the frame driver.
    let result = result.map(|ended| ended.unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
    if unsafe { current_id(image) } != before {
        return Err(Error::Scope);
    }
    result.ok_or(Error::Scope)
}

/// The framework's script thread, once started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub id: u32,
}

impl Owner {
    /// Start the framework's script: a copy of the host script, at priority 100. A copy that
    /// cannot be set up is ended again.
    ///
    /// # Safety
    /// On the thread that runs the game's scripts this frame (from the frame driver), once.
    pub unsafe fn start(image: &Image, verified: Verified) -> Result<Owner, Error> {
        if !verified.all(&REQUIRED) {
            return Err(Error::Natives(
                REQUIRED
                    .iter()
                    .copied()
                    .filter(|&i| !verified.has(i))
                    .collect(),
            ));
        }
        game_ready(image)?;
        let host = host(image).ok_or(Error::NoHost)?;

        // SAFETY (all calls below): the scripts' thread, game ready, natives verified, inside a
        // scope.
        let started = unsafe {
            within(image, &host, || {
                natives::call(
                    image,
                    natives::START_SCRIPT,
                    &[u64::from(host.hash), 0, host.entry],
                )
            })?
        };
        let id = u32::try_from(started[0])
            .ok()
            .filter(|&id| id != 0)
            .ok_or(Error::Start)?;
        let ours = unsafe { lookup(image, id) }
            .filter(|t| t.hash == host.hash)
            .ok_or(Error::Start)?;

        let prioritised = unsafe {
            within(image, &ours, || {
                natives::call(
                    image,
                    natives::SET_THREAD_PRIORITY,
                    &[u64::from(OWNED_PRIORITY)],
                );
            })
        };
        let set = prioritised.is_ok()
            && unsafe { lookup(image, id) }.is_some_and(|t| {
                t.hash == host.hash
                    && t.state == OWNED_STATE
                    && t.priority == OWNED_PRIORITY
                    && t.program != 0
            });
        if !set {
            // End the half-set-up copy from the host's scope so it does not run on its own.
            let _ = unsafe {
                within(image, &host, || {
                    natives::call(image, natives::TERMINATE_THREAD, &[u64::from(id)])
                })
            };
            return Err(Error::Priority);
        }
        Ok(Owner { id })
    }

    /// End the framework's script thread from the host script's scope, the way a copy that
    /// could not be set up is ended ([`Owner::start`]): what the game ties to the thread goes
    /// with it. A new one is started with [`Owner::start`].
    ///
    /// # Safety
    /// On the thread that runs the game's scripts this frame (from the frame driver), outside
    /// the owner's scope.
    pub unsafe fn end(&self, image: &Image) -> Result<(), Error> {
        let host = host(image).ok_or(Error::NoHost)?;
        // SAFETY: the caller's promise; the native takes one cell, the thread's id.
        unsafe {
            within(image, &host, || {
                natives::call(image, natives::TERMINATE_THREAD, &[u64::from(self.id)])
            })?
        };
        Ok(())
    }

    /// Run `body` inside the framework's script scope, after checking the thread is still ours.
    ///
    /// # Safety
    /// On the thread that runs the game's scripts this frame (from the frame driver).
    pub unsafe fn tick<R>(&self, image: &Image, body: impl FnOnce() -> R) -> Result<R, Error> {
        let thread = unsafe { lookup(image, self.id) }
            .filter(|t| {
                t.hash == HOST_SCRIPT_HASH && t.state == OWNED_STATE && t.priority == OWNED_PRIORITY
            })
            .ok_or(Error::Lost)?;
        unsafe { within(image, &thread, body) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(base: u64) -> Vec<u8> {
        let mut b = vec![0u8; field::SPAN];
        b[..8].copy_from_slice(&(base + THREAD_VTABLE).to_le_bytes());
        b[field::PROGRAM..field::PROGRAM + 8].copy_from_slice(&0xAAAA_0000u64.to_le_bytes());
        b[field::HASH..field::HASH + 4].copy_from_slice(&HOST_SCRIPT_HASH.to_le_bytes());
        b[field::ENTRY..field::ENTRY + 8].copy_from_slice(&0x1000u64.to_le_bytes());
        b[field::STATE] = 2;
        b[field::STATE + 1] = 0xFF; // only the low byte is the state
        b[field::ID..field::ID + 4].copy_from_slice(&42u32.to_le_bytes());
        b[field::PRIORITY..field::PRIORITY + 4].copy_from_slice(&100u32.to_le_bytes());
        b
    }

    #[test]
    fn outside_the_games_frame_only_the_factory_says_that_the_game_is_up() {
        let inside = Signs {
            flag: Some(1),
            in_use: Some(0x1000),
            known: 0x1000,
        };
        assert!(inside.factory() && inside.ready().is_ok());
        let outside = Signs {
            flag: Some(0),
            ..inside
        };
        assert!(outside.factory() && matches!(outside.ready(), Err(Error::NotReady)));
        let other_build = Signs {
            in_use: Some(0x2000),
            ..inside
        };
        assert!(!other_build.factory() && matches!(other_build.ready(), Err(Error::Factory)));
    }

    #[test]
    fn decodes_a_script_thread() {
        let t = decode(0x1_4000_0000, 0x5000_0000, &block(0x1_4000_0000)).unwrap();
        assert_eq!(
            t,
            Thread {
                address: 0x5000_0000,
                kind: Kind::Program,
                id: 42,
                hash: HOST_SCRIPT_HASH,
                state: 2,
                priority: 100,
                entry: 0x1000,
                program: 0xAAAA_0000
            }
        );
    }

    #[test]
    fn decodes_the_other_kind_of_script_thread() {
        let mut b = block(0x1_4000_0000);
        b[..8].copy_from_slice(&(0x1_4000_0000 + THREAD_VTABLE_2).to_le_bytes());
        let t = decode(0x1_4000_0000, 0x5000_0000, &b).unwrap();
        assert_eq!((t.id, t.kind), (42, Kind::Animation));
    }

    #[test]
    fn rejects_anything_that_is_not_a_script_thread() {
        assert!(decode(0x1_4000_0000, 0x5000_0000, &block(0x1_5000_0000)).is_none());
        assert!(decode(0x1_4000_0000, 0x5000_0000, &block(0x1_4000_0000)[..0x100]).is_none());
    }
}

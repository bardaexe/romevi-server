// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Our movie in the game's list of movies to draw.
//!
//! The game draws its movies from a list of drawables (an array at [`LIST`], sorted by order,
//! under its own lock). At the end of each update (`+0xCAB0F0` → `+0x542F160`) it asks every
//! drawable for a draw command (class slot [`SLOT_BUILD`]) into one of three command buffers; the
//! render thread then runs the commands of each pass (`+0x4FC67A0`, filtered by order and two
//! flags), and each command displays its movie's capture with the render thread's renderer
//! (`+0x4FC6880` → `+0x118730` → `+0x40395E0`). The command holds a reference to the movie until
//! its buffer is reused, three updates later.
//!
//! The framework's present hook is not used: it runs after the game's frame, on the runtime's
//! side, with no render context of the game's (`+0x41F380` takes it from the render thread's own
//! storage).
//!
//! Ours is a drawable of our own memory with a class table of our own: the game's build and size
//! functions in their slots ([`super::DRAWABLE_BUILD`], [`super::DRAWABLE_SIZE`]), a kind function
//! answering 0 for the add's second flag, and a do-nothing function in every other slot (none is
//! called by the add, the gathering or the remove). The game's build reads only the fields set
//! here: the holder (the movie and its last capture, as the game's wrapper keeps them at `+0xC0`
//! and `+0xE8`), no control block, no advancing of its own, and the command's layer word.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Engine, guarded};

/// The class slots the add and the gathering call: the second flag's kind (`fn(drawable, key)`),
/// the command builder (`fn(drawable, memory) -> command`) and its size (`fn(drawable) -> u32`).
pub const SLOT_KIND: u64 = 0x18;
pub const SLOT_BUILD: u64 = 0x98;
pub const SLOT_SIZE: u64 = 0xA0;
/// Slots in our class table: up to the size's.
const TABLE_SLOTS: usize = (SLOT_SIZE / WORD) as usize + 1;
const WORD: u64 = 8;

/// The list: its array of drawable pointers and its count (u32), in the image's data.
pub const LIST: u64 = 0x74F_76B0;
pub const LIST_COUNT: u64 = 0x74F_76AC;

/// A drawable's fields (0xD0 bytes, the game's class `+0x19C36E0` makes).
pub mod layout {
    /// The draw key the add writes: `+0x48` the order (i32), `+0x4C` a scale (f32), `+0x50` the
    /// screen flag, `+0x51` the second flag.
    pub const KEY: u64 = 0x40;
    pub const KEY_ORDER: u64 = 0x48;
    pub const KEY_SCREEN: u64 = 0x50;
    pub const KEY_SECOND: u64 = 0x51;
    /// The order asked (i32): the add keeps it as the key's order (at least 0 on the screen).
    pub const ORDER: u64 = 0x58;
    /// The holder of the movie and its capture.
    pub const HOLDER: u64 = 0x78;
    /// The holder's control block (none: the build adds no reference).
    pub const CONTROL: u64 = 0x80;
    /// The command's layer word, 2 in every drawable of the dump; a byte at `+0xCF` not 0 would
    /// make the render thread advance the movie itself.
    pub const LAYER: u64 = 0xC8;
    pub const BYTES: u64 = 0xD0;
    /// The holder's movie and last capture (the game's wrapper keeps them there).
    pub const HOLDER_MOVIE: u64 = 0xC0;
    pub const HOLDER_CAPTURE: u64 = 0xE8;
    pub const HOLDER_BYTES: u64 = 0xF0;
}

/// The layer word every drawable of the game had.
const LAYER: u64 = 2;
/// The add's screen flag: drawn in the passes over the screen, not in the world's.
const ON_SCREEN: u32 = 1;

/// Calls the game made to a slot of ours it should never call.
static UNEXPECTED: AtomicU64 = AtomicU64::new(0);

/// How many calls reached a slot of ours that the add, the gathering and the remove never call.
pub fn unexpected_calls() -> u64 {
    UNEXPECTED.load(Ordering::Relaxed)
}

unsafe extern "C" fn unused(_this: *mut c_void, _argument: *mut c_void) -> u64 {
    UNEXPECTED.fetch_add(1, Ordering::Relaxed);
    0
}

/// The second flag of the key: 0, so the screen passes draw the command.
unsafe extern "C" fn second_kind(_this: *mut c_void, _key: *mut c_void) -> u64 {
    0
}

/// A drawable of ours, its holder and its class table, at addresses that never move.
pub struct Drawable {
    object: Box<[AtomicU64; (layout::BYTES / WORD) as usize]>,
    holder: Box<[AtomicU64; (layout::HOLDER_BYTES / WORD) as usize]>,
    table: Box<[u64; TABLE_SLOTS]>,
    unregister: u64,
    registered: bool,
}

fn word_at(offset: u64) -> usize {
    (offset / WORD) as usize
}

impl Drawable {
    /// A drawable for `movie` at `order` among the game's screen movies (0 and above), not yet in
    /// the list.
    pub fn new(engine: &Engine, movie: u64, order: i32) -> Self {
        let mut table = Box::new([unused as *const () as u64; TABLE_SLOTS]);
        table[word_at(SLOT_KIND)] = second_kind as *const () as u64;
        table[word_at(SLOT_BUILD)] = engine.at(super::BUILD.rva);
        table[word_at(SLOT_SIZE)] = engine.at(super::COMMAND_SIZE.rva);
        let object = Box::new(std::array::from_fn(|_| AtomicU64::new(0)));
        let holder: Box<[AtomicU64; (layout::HOLDER_BYTES / WORD) as usize]> =
            Box::new(std::array::from_fn(|_| AtomicU64::new(0)));
        object[0].store(table.as_ptr() as u64, Ordering::Relaxed);
        object[word_at(layout::ORDER)].store(u64::from(order.max(0) as u32), Ordering::Relaxed);
        object[word_at(layout::HOLDER)].store(holder.as_ptr() as u64, Ordering::Relaxed);
        object[word_at(layout::CONTROL)].store(0, Ordering::Relaxed);
        object[word_at(layout::LAYER)].store(LAYER, Ordering::Relaxed);
        holder[word_at(layout::HOLDER_MOVIE)].store(movie, Ordering::Relaxed);
        Self {
            object,
            holder,
            table,
            unregister: engine.at(super::UNREGISTER.rva),
            registered: false,
        }
    }

    /// The drawable's address, as the list holds it.
    pub fn address(&self) -> u64 {
        self.object.as_ptr() as u64
    }

    /// The capture the next draw command shows (what the movie's advance gave).
    pub fn show(&self, capture: u64) {
        self.holder[word_at(layout::HOLDER_CAPTURE)].store(capture, Ordering::Release);
    }

    /// Whether it is in the list.
    pub fn registered(&self) -> bool {
        self.registered
    }

    /// Put it in the list; from the next update on the game draws its movie.
    ///
    /// # Safety
    /// On the thread that advances the movie; the movie is live.
    pub unsafe fn register(&mut self, engine: &Engine) -> Result<(), super::movie::Failure> {
        if self.registered {
            return Ok(());
        }
        let add = engine.at(super::REGISTER.rva);
        let object = self.address();
        // SAFETY: the checked add, on a drawable whose every slot the add and the gathering
        // call is set; it takes the list's lock itself.
        unsafe {
            guarded(&mut || {
                let add: unsafe extern "C" fn(u64, u32) = std::mem::transmute(add as usize);
                add(object, ON_SCREEN);
            })
        }?;
        self.registered = true;
        Ok(())
    }

    /// Take it out of the list; the game builds no more commands from it. Commands already built
    /// hold their own reference to the movie.
    pub fn unregister(&mut self) {
        if !self.registered {
            return;
        }
        let remove = self.unregister;
        let object = self.address();
        // SAFETY: the checked remove, which takes the list's lock itself; the drawable is in the
        // list.
        let _ = unsafe {
            guarded(&mut || {
                let remove: unsafe extern "C" fn(u64) = std::mem::transmute(remove as usize);
                remove(object);
            })
        };
        self.registered = false;
    }

    /// The table's slots, for tests.
    pub fn table(&self) -> &[u64; TABLE_SLOTS] {
        &self.table
    }
}

impl Drop for Drawable {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// One drawable of the game's list, as the log shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    pub order: i32,
    pub screen: bool,
    pub second: bool,
    /// Its class table is the game's drawable class.
    pub games: bool,
}

/// The game's list as it is now (read without its lock: for the log only).
pub fn list(engine: &Engine) -> Vec<Listed> {
    let image = engine.image;
    let count = image.read_u32(engine.at(LIST_COUNT)).unwrap_or(0);
    let array = image.read_u64(engine.at(LIST)).unwrap_or(0);
    if array == 0 {
        return Vec::new();
    }
    (0..u64::from(count.min(MOST_LISTED)))
        .filter_map(|index| {
            let drawable = image.read_u64(array + index * WORD)?;
            let key = image.read::<4>(drawable + layout::KEY_ORDER)?;
            let flags = image.read::<2>(drawable + layout::KEY_SCREEN)?;
            Some(Listed {
                order: i32::from_le_bytes(key),
                screen: flags[0] != 0,
                second: flags[1] != 0,
                games: image.read_u64(drawable)? == engine.at(super::DRAWABLE_TABLE),
            })
        })
        .collect()
}

/// The most drawables [`list`] reads (the game's command buffers hold 213 commands).
pub const MOST_LISTED: u32 = 64;

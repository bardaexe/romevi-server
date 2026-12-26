// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own side of [`Game`]: its raw streamer, its streaming modules and the archetype
//! store (with how full it is, [`super::slots`]), called on the framework's script thread under
//! the native lock. Every function was compared with its bytes ([`code::supported`]) and the raw
//! streamer's vtable with the functions it must name before the first call ([`Live::open`]).

use super::code::{self, MAP_TYPES_STORE, MAP_TYPES_TYPE};
use super::routes::{Entry, Game, Raw, Refusal, Slot};
use crate::image::Image;
use std::ffi::{CString, c_void};

/// The raw streamer's answer for a file it refused.
const NO_ENTRY: u16 = 0xFFFF;
/// The file types the streamer knows are below this.
const NO_TYPE: u32 = 0xFF;
/// A module's answer for a name it has no slot of (and the mask of a local slot).
const NO_SLOT: u32 = 0x3F_FFFF;
/// No streaming index.
const NO_INDEX: u32 = 0xFFFF_FFFF;
/// The bits of a streaming index; all of them set is none (as the game's own setters read it).
const INDEX_MASK: u32 = 0x0FFF_FFFF;
/// A streaming module's fields: its first streaming index, its pool.
const MODULE_BASE_INDEX: u64 = 0x08;
const MODULE_POOL: u64 = 0x0C;
/// A streaming module's vtable slots: find a slot by name, and whether names are 64-bit.
const MODULE_FIND: u64 = 0x10;
const MODULE_USES_HASH64: u64 = 0xC8;
/// The kinds of name a module looks a slot up by.
const KEY_HASH32: u32 = 3;
const KEY_HASH64: u32 = 4;
/// A store index: the pool's bits above the local slot.
const POOL_MASK: u32 = 0x3F;
const POOL_SHIFT: u32 = 22;
/// The byte of a store slot record that marks it permanent, and its bit.
const SLOT_PERMANENT_BYTE: usize = 0xC;
const SLOT_PERMANENT_BIT: u8 = 1;
/// The flags of a permanent archetype request, as the game's own data loader gives them.
const REQUEST_FLAGS: u16 = 2;
/// The lookup record answers at most this in `inserted` when the request was taken.
const REQUEST_TAKEN: u8 = 1;
/// The title's code lies in this range of its image: a vtable entry outside it is not called.
const TEXT: std::ops::Range<u64> = 0x1000..0x5F4_0966;

/// A module's lookup key.
#[repr(C)]
struct Key {
    kind: u32,
    pad: u32,
    hash: u64,
}

/// The record the archetype request fills.
#[repr(C)]
#[derive(Default)]
struct Lookup {
    table: usize,
    capacity: u32,
    slot: u32,
    inserted: u8,
}

/// The game's streaming, once it is up.
pub struct Live<'a> {
    image: &'a Image,
    streamer: u64,
}

impl<'a> Live<'a> {
    /// The game's streaming, when this is the build the addresses are for and it is up.
    pub fn open(image: &'a Image) -> Result<Self, Refusal> {
        if !code::supported(image) {
            return Err("this game is not the build the streaming addresses are for");
        }
        if image
            .read_u64(image.at(code::STREAMING_MANAGER))
            .unwrap_or(0)
            == 0
        {
            return Err("the game's streaming is not up yet");
        }
        let streamer = image
            .read_u64(image.at(code::RAW_STREAMER))
            .filter(|&at| at != 0)
            .ok_or("the game's raw streamer is not up yet")?;
        let vtable = image.at(code::RAW_VTABLE);
        if image.read_u64(streamer) != Some(vtable) {
            return Err("the game's raw streamer is not the one expected");
        }
        for (slot, function) in code::SLOTS {
            if image.read_u64(vtable + slot) != Some(image.at(function.rva)) {
                return Err("the raw streamer's calls are not where they are expected");
            }
        }
        Ok(Self { image, streamer })
    }

    fn function(&self, code: &crate::ui::code::Code) -> usize {
        self.image.at(code.rva) as usize
    }

    fn inside_text(&self, at: u64) -> bool {
        at.checked_sub(self.image.at(0))
            .is_some_and(|rva| TEXT.contains(&rva))
    }

    /// The streaming module of `type_id`, its vtable and its first index.
    fn module(&self, type_id: u32) -> Result<(u64, u64, u32), Refusal> {
        // SAFETY: checked against its bytes; takes a type id and returns a pointer or null.
        let module = unsafe {
            let module: unsafe extern "C" fn(u32) -> *mut c_void =
                std::mem::transmute(self.function(&code::MODULE));
            module(type_id) as u64
        };
        if module == 0 {
            return Err("the game has no streaming module for the file's type");
        }
        let vtable = self
            .image
            .read_u64(module)
            .filter(|&at| at != 0)
            .ok_or("the streaming module is not readable")?;
        let base = self
            .image
            .read_u32(module + MODULE_BASE_INDEX)
            .ok_or("the streaming module is not readable")?;
        Ok((module, vtable, base))
    }
}

impl Game for Live<'_> {
    fn bind(&mut self, path: &str) -> Result<Raw, Refusal> {
        let path = CString::new(path).map_err(|_| "the path has a NUL")?;
        let streamer = self.streamer as *mut c_void;
        // SAFETY: each function was compared with its bytes and is the one the streamer's own
        // vtable names; the streamer is the game's, the path outlives the calls.
        unsafe {
            let entry: unsafe extern "C" fn(*mut c_void, *const std::ffi::c_char) -> u16 =
                std::mem::transmute(self.function(&code::ENTRY));
            let hash32: unsafe extern "C" fn(*mut c_void, u32) -> u32 =
                std::mem::transmute(self.function(&code::HASH32));
            let hash64: unsafe extern "C" fn(*mut c_void, u32) -> u64 =
                std::mem::transmute(self.function(&code::HASH64));
            let file_type: unsafe extern "C" fn(*mut c_void, u32) -> u32 =
                std::mem::transmute(self.function(&code::FILE_TYPE));
            let resource: unsafe extern "C" fn(*mut c_void, u32) -> u8 =
                std::mem::transmute(self.function(&code::IS_RESOURCE));
            let index = entry(streamer, path.as_ptr());
            if index == NO_ENTRY {
                return Err("the game's raw streamer refused the file");
            }
            let handle = u32::from(index);
            let type_id = file_type(streamer, handle);
            if type_id >= NO_TYPE {
                return Err("the game does not know the file's type");
            }
            let (hash32, hash64) = (hash32(streamer, handle), hash64(streamer, handle));
            if hash32 == 0 && hash64 == 0 {
                return Err("the game found no name in the file's path");
            }
            Ok(Raw {
                index,
                type_id,
                hash32,
                hash64,
                resource: resource(streamer, handle) != 0,
            })
        }
    }

    fn find(&mut self, raw: &Raw) -> Result<Option<Slot>, Refusal> {
        let (module, vtable, base) = self.module(raw.type_id)?;
        let uses64 = self.image.read_u64(vtable + MODULE_USES_HASH64);
        let find = self.image.read_u64(vtable + MODULE_FIND);
        let (Some(uses64), Some(find)) = (uses64, find) else {
            return Err("the streaming module is not readable");
        };
        if !self.inside_text(uses64) || !self.inside_text(find) {
            return Err("the streaming module is not as expected");
        }
        // SAFETY: both are the module's own vtable entries inside the title's code; the
        // module, key and out value live through the calls.
        unsafe {
            let uses64: unsafe extern "C" fn(*mut c_void) -> u8 =
                std::mem::transmute(uses64 as usize);
            let find: unsafe extern "C" fn(*mut c_void, *mut u32, *const Key) =
                std::mem::transmute(find as usize);
            let make: unsafe extern "C" fn(u32, *mut u32, u32) -> *mut u32 =
                std::mem::transmute(self.function(&code::MAKE_INDEX));
            let key = if uses64(module as *mut c_void) != 0 {
                Key {
                    kind: KEY_HASH64,
                    pad: 0,
                    hash: raw.hash64,
                }
            } else {
                Key {
                    kind: KEY_HASH32,
                    pad: 0,
                    hash: u64::from(raw.hash32),
                }
            };
            let mut local = NO_SLOT;
            find(module as *mut c_void, &mut local, &key);
            if local == NO_SLOT {
                return Ok(None);
            }
            let mut index = NO_INDEX;
            make(base, &mut index, local);
            if index == NO_INDEX {
                return Err("the game gave no streaming index for the asset");
            }
            Ok(Some(index))
        }
    }

    fn loaded(&mut self, slot: Slot) -> bool {
        // SAFETY: checked against its bytes; reads the state of a streaming index.
        unsafe {
            let loaded: unsafe extern "C" fn(u32) -> u8 =
                std::mem::transmute(self.function(&code::IS_LOADED));
            loaded(slot) != 0
        }
    }

    fn room(&mut self, raw: &Raw) -> Result<u32, Refusal> {
        if raw.type_id != MAP_TYPES_TYPE {
            return Ok(u32::MAX);
        }
        let (module, _, _) = self.module(MAP_TYPES_TYPE)?;
        if module != self.image.at(MAP_TYPES_STORE) {
            return Err("the archetype store is not where it is expected");
        }
        Ok(super::slots::free(self.image, module))
    }

    fn add(&mut self, raw: &Raw) -> Result<Slot, Refusal> {
        let mut index = NO_INDEX;
        // SAFETY: checked against its bytes; only called after `find` missed, so the slot it
        // makes does not exist (the case it traps on is never reached).
        unsafe {
            let register: unsafe extern "C" fn(*mut u32, u32) -> *mut u32 =
                std::mem::transmute(self.function(&code::REGISTER));
            register(&mut index, u32::from(raw.index));
        }
        if index == NO_INDEX || index & INDEX_MASK == INDEX_MASK {
            return Err("the game did not register the file");
        }
        Ok(index)
    }

    fn entry(&mut self, slot: Slot) -> Result<Entry, Refusal> {
        let index = slot & INDEX_MASK;
        if index == INDEX_MASK {
            return Err("the asset has no streaming index");
        }
        let table = |rva: u64| {
            self.image
                .read_u64(self.image.at(rva))
                .filter(|&at| at != 0)
        };
        let (Some(handles), Some(bits)) = (table(code::HANDLES), table(code::RESOURCE_BITS)) else {
            return Err("the game's table of files is not up yet");
        };
        let word = |table: u64, at: u32| {
            self.image
                .read_u32(table + u64::from(at) * size_of::<u32>() as u64)
        };
        let (Some(handle), Some(bits)) = (word(handles, index), word(bits, index / u32::BITS))
        else {
            return Err("the game's table of files is not readable");
        };
        Ok(Entry {
            handle,
            resource: bits >> (index % u32::BITS) & 1 != 0,
        })
    }

    fn point(&mut self, slot: Slot, entry: Entry) -> Result<(), Refusal> {
        // SAFETY: checked against their bytes; the slot exists and is not loaded (`loaded`).
        unsafe {
            let set: unsafe extern "C" fn(*mut u32, u32) =
                std::mem::transmute(self.function(&code::SET_HANDLE));
            let flag: unsafe extern "C" fn(u32, u8) =
                std::mem::transmute(self.function(&code::SET_RESOURCE));
            let mut index = slot;
            set(&mut index, entry.handle);
            flag(slot, u8::from(entry.resource));
        }
        Ok(())
    }

    fn request_archetypes(&mut self, slot: Slot) -> Result<(), Refusal> {
        let (module, _, base) = self.module(MAP_TYPES_TYPE)?;
        if module != self.image.at(MAP_TYPES_STORE) {
            return Err("the archetype store is not where it is expected");
        }
        let pool = self
            .image
            .read_u32(module + MODULE_POOL)
            .ok_or("the archetype store is not readable")?;
        let local = slot.checked_sub(base).filter(|&local| local < NO_SLOT);
        let local = local.ok_or("the archetype file's index is not the store's")?;
        let store_index = (pool & POOL_MASK) << POOL_SHIFT | local;
        let mut lookup = Lookup {
            inserted: u8::MAX,
            ..Lookup::default()
        };
        // SAFETY: checked against their bytes; the record is the store's own (its slot
        // getter), the permanent bit is what the game's own data loader sets before the same
        // request, and every argument lives through the call.
        unsafe {
            let slot_record: unsafe extern "C" fn(*mut c_void, u32) -> *mut u8 =
                std::mem::transmute(self.function(&code::MODULE_SLOT));
            let request: unsafe extern "C" fn(*mut Lookup, *const u32, *const u32, *const u16) =
                std::mem::transmute(self.function(&code::REQUEST_MAP_TYPES));
            let record = slot_record(module as *mut c_void, store_index);
            if record.is_null() {
                return Err("the archetype store has no record for the file");
            }
            *record.add(SLOT_PERMANENT_BYTE) |= SLOT_PERMANENT_BIT;
            request(&mut lookup, &store_index, &slot, &REQUEST_FLAGS);
        }
        if lookup.inserted > REQUEST_TAKEN {
            return Err("the game refused the archetype request");
        }
        Ok(())
    }
}

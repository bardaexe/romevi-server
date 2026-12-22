// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own side of [`Game`]: its store and alias tables, read with the runtime's guarded
//! reads and checked for sense, and its own loaders, called on the framework's script thread
//! under the native lock and the game's mount mutex (taken by [`Live::open`], given back when
//! the [`Live`] is dropped). Every function was compared with its bytes ([`code::supported`])
//! before the first call.

use super::code;
use super::routes::{Game, Gate, Record};
use crate::image::{Image, plausible};
use std::ffi::{CString, c_char, c_void};

/// The most stores or alias tables the game holds without trapping: its loaders trap when a
/// load would make 255.
const MAX_TABLES: u32 = 254;
/// Bytes of a pointer in the game's tables.
const POINTER: u64 = 8;

/// The game's stores, while the mount mutex is held.
pub struct Live<'a> {
    image: &'a Image,
}

impl<'a> Live<'a> {
    /// The game's stores, when this is the build the addresses are for and the game can be
    /// asked now; the mount mutex is held from here until the [`Live`] is dropped.
    pub fn open(image: &'a Image) -> Result<Self, Gate> {
        if !code::supported(image) {
            return Err(Gate::Refused(
                "this game is not the build the texture stores' addresses are for",
            ));
        }
        let g_device = image.at(code::G_DEVICE);
        if image.read_u64(g_device) != Some(image.at(code::G_DEVICE_VTABLE)) {
            return Err(Gate::Refused(
                "the game's file device is not the one expected",
            ));
        }
        let (stores, tables) =
            counts(image).ok_or(Gate::Refused("the game's texture tables are not readable"))?;
        // SAFETY: checked against its bytes; reads the two counts and takes nothing.
        let mark = unsafe {
            let current: unsafe extern "C" fn() -> u32 =
                std::mem::transmute(image.at(code::CURRENT_MARK.rva) as usize);
            current()
        };
        let sense =
            stores <= MAX_TABLES && tables <= MAX_TABLES && mark == ((tables << 16) | stores);
        if !sense {
            return Err(Gate::Refused("the game's texture tables make no sense"));
        }
        if image.read_u64(image.at(code::GRAPHICS_READY)).unwrap_or(0) == 0 {
            return Err(Gate::Wait);
        }
        if image.read_u64(image.at(code::STORE_DEVICE)) != Some(g_device) {
            return Err(Gate::Wait);
        }
        let live = Live { image };
        // SAFETY: checked against its bytes; the mutex is the game's own, as its own store
        // loads take it; given back in `drop`.
        unsafe { live.call_mutex(&code::LOCK) };
        Ok(live)
    }

    fn function(&self, code: &crate::ui::code::Code) -> usize {
        self.image.at(code.rva) as usize
    }

    /// Lock or unlock the mount mutex.
    ///
    /// # Safety
    /// `code` is [`code::LOCK`] or [`code::UNLOCK`], in pairs.
    unsafe fn call_mutex(&self, code: &crate::ui::code::Code) {
        let mutex = self.image.at(code::MOUNT_MUTEX) as *mut c_void;
        // SAFETY: the caller's promise; both take the mutex's address.
        unsafe {
            let call: unsafe extern "C" fn(*mut c_void) = std::mem::transmute(self.function(code));
            call(mutex);
        }
    }

    /// A pointer of the table at `table`, entry `index`, below `count`.
    fn entry(&self, table: u64, index: u32, count: u32) -> Option<u64> {
        if index >= count {
            return None;
        }
        let at = self.image.at(table) + u64::from(index) * POINTER;
        self.image
            .read_u64(at)
            .filter(|&pointer| plausible(pointer))
    }
}

impl Drop for Live<'_> {
    fn drop(&mut self) {
        // SAFETY: `open` took the mutex; this gives it back once.
        unsafe { self.call_mutex(&code::UNLOCK) };
    }
}

/// The counts of stores and alias tables.
fn counts(image: &Image) -> Option<(u32, u32)> {
    let stores = image.read_u32(image.at(code::STORE_COUNT))?;
    let tables = image.read_u32(image.at(code::ALIAS_COUNT))?;
    Some((stores, tables))
}

impl Game for Live<'_> {
    fn gate(&mut self) -> Result<(), Gate> {
        // `open` checked it.
        Ok(())
    }

    fn counts(&mut self) -> (u32, u32) {
        counts(self.image).unwrap_or((MAX_TABLES, MAX_TABLES))
    }

    fn store(&mut self, index: u32) -> Option<Record> {
        let (stores, _) = self.counts();
        let at = self.entry(code::STORES, index, stores)?;
        Some(Record {
            at,
            path_hash: self.image.read_u32(at + code::STORE_RECORD_PATH_HASH)?,
            count: self.image.read_u32(at + code::STORE_RECORD_COUNT)?,
        })
    }

    fn alias_table(&mut self, index: u32) -> Option<Record> {
        let (_, tables) = self.counts();
        let at = self.entry(code::ALIAS_TABLES, index, tables)?;
        Some(Record {
            at,
            path_hash: 0,
            count: 0,
        })
    }

    fn load_store(&mut self, path: &str) -> bool {
        let (stores, _) = self.counts();
        let Ok(path) = CString::new(path) else {
            return false;
        };
        if stores >= MAX_TABLES {
            return false;
        }
        // SAFETY: checked against its bytes; the mount mutex is held, as the game's own load
        // holds it, and the path outlives the call.
        unsafe {
            let load: unsafe extern "C" fn(*const c_char) -> u8 =
                std::mem::transmute(self.function(&code::LOAD_STORE));
            load(path.as_ptr()) != 0
        }
    }

    fn load_alias(&mut self, path: &str) {
        let (_, tables) = self.counts();
        let Ok(path) = CString::new(path) else {
            return;
        };
        if tables >= MAX_TABLES {
            return;
        }
        // SAFETY: as `load_store`.
        unsafe {
            let load: unsafe extern "C" fn(*const c_char) =
                std::mem::transmute(self.function(&code::LOAD_ALIAS));
            load(path.as_ptr());
        }
    }

    fn truncate(&mut self, mark: u32) {
        // SAFETY: checked against its bytes; the mount mutex is held, as the game's own
        // truncation holds it. The routes keep every store (the store part of the mark is the
        // count), so no store with a resident texture is removed (the case it traps on).
        unsafe {
            let truncate: unsafe extern "C" fn(u32) =
                std::mem::transmute(self.function(&code::TRUNCATE));
            truncate(mark);
        }
    }

    fn resolve(&mut self, key: u64) -> u64 {
        // SAFETY: checked against its bytes; takes the key by value and its own read lock.
        unsafe {
            let resolve: unsafe extern "C" fn(u64) -> u64 =
                std::mem::transmute(self.function(&code::RESOLVE_ALIAS));
            resolve(key)
        }
    }

    fn has(&mut self, key: u64) -> bool {
        // SAFETY: checked against its bytes; takes the key by value and its own read lock.
        unsafe {
            let find: unsafe extern "C" fn(u64) -> *mut c_void =
                std::mem::transmute(self.function(&code::FIND));
            !find(key).is_null()
        }
    }

    fn device_kept(&mut self) -> bool {
        let at = self.image.at(code::STORE_DEVICE);
        let g_device = self.image.at(code::G_DEVICE);
        if self.image.read_u64(at) == Some(g_device) {
            return true;
        }
        // SAFETY: the game's own global of the device stores are opened with, written under
        // the mount mutex every load of the game takes; the value is the game's static `g:`
        // device, which `open` checked.
        unsafe { std::ptr::write_volatile(at as *mut u64, g_device) };
        false
    }
}

/// One line about the game's texture tables, for the debug probe: the counts, the game's mark,
/// whether the index is built, whether the stores' device is `g:`, and the classes.
pub fn census(image: &Image) -> String {
    let read32 = |rva| image.read_u32(image.at(rva));
    let byte = |rva| image.read::<1>(image.at(rva)).map(|[value]| value);
    let device = image.read_u64(image.at(code::STORE_DEVICE));
    format!(
        "stores {:?}, alias tables {:?}, game mark {:?} (taken {:?}), index built {:?}, \
         device g: {}, classes {:?}, build {}",
        read32(code::STORE_COUNT),
        read32(code::ALIAS_COUNT),
        read32(code::GAME_MARK).map(|mark| format!("{mark:#x}")),
        byte(code::GAME_MARK_TAKEN),
        byte(code::INDEX_BUILT),
        device == Some(image.at(code::G_DEVICE)),
        read32(code::CLASS_COUNT),
        if code::supported(image) {
            "known"
        } else {
            "unknown"
        },
    )
}

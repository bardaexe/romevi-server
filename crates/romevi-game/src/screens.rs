// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's UI movies, taken off the screen whole and put back: the HUD (`hud`) and the
//! minimap (`minimap`).
//!
//! The game draws its UI movies from one list, [`DRAW_LIST`]: `{u32 capacity, u32 count,
//! u64 items}`, an array of pointers. Its register (`+0x102D800`) grows the array when the count
//! reaches the capacity and appends; its unregister ([`UNREGISTER`]) takes one out and closes
//! the gap; its draw pass (`+0x542F160`) walks it. All three hold the list's lock
//! ([`DRAW_LOCK`], entered with [`LOCK_ENTER`], left with [`LOCK_LEAVE`]). A movie's object has
//! the vtable [`MOVIE_VTABLE`] and its name (a `char*`) at [`MOVIE_NAME`].
//!
//! Hidden, the movies of one name are taken out of the list under its lock and kept aside;
//! shown, they are put back where they were, in their old order. The unregister is never called:
//! it frees what must be put back. An item whose vtable is not a movie's is never touched. The
//! unregister's bytes, which name the lock, its enter and leave and the list, are checked against
//! this build before anything is read.

use crate::image::{HEAP, Image, LOWEST_ADDRESS};

/// The draw list: the capacity, the count and the array's pointer at these offsets.
pub const DRAW_LIST: u64 = 0x74F_76A8;
const CAPACITY: u64 = 0x0;
const COUNT: u64 = 0x4;
const ITEMS: u64 = 0x8;
/// The list's lock, and the game's functions that enter and leave it (`rcx` = the lock).
pub const DRAW_LOCK: u64 = 0x74F_7688;
pub const LOCK_ENTER: u64 = 0x4B40;
pub const LOCK_LEAVE: u64 = 0x4D9_DAB0;
/// A UI movie's vtable, and where its name's pointer is.
pub const MOVIE_VTABLE: u64 = 0x61B_4FA0;
pub const MOVIE_NAME: u64 = 0xB8;

/// The unregister: `push rsi; push rdi; sub rsp,0x28; mov rsi,rcx; lea rcx,[DRAW_LOCK];
/// call LOCK_ENTER; mov edi,[DRAW_LIST+COUNT]`.
pub const UNREGISTER: u64 = 0x102_D8E0;
pub const UNREGISTER_ENTRY: [u8; 27] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x8D, 0x0D, 0x98, 0x9D, 0x4C, 0x06,
    0xE8, 0x4B, 0x72, 0xFD, 0xFE, 0x8B, 0x3D, 0xB1, 0x9D, 0x4C, 0x06,
];
/// Its end: `lea rcx,[DRAW_LOCK]; add rsp,0x28; pop rdi; pop rsi; jmp LOCK_LEAVE`.
pub const UNREGISTER_END_AT: u64 = 0x102_D950;
pub const UNREGISTER_END: [u8; 18] = [
    0x48, 0x8D, 0x0D, 0x31, 0x9D, 0x4C, 0x06, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xE9, 0x4E, 0x01,
    0xD7, 0x03,
];

/// The most items the list is read with: the dump had 12.
pub const MAX_MOVIES: u32 = 256;
/// The longest movie name read.
const MAX_NAME: usize = 64;
/// Bytes per item.
const POINTER: u64 = 8;

/// A movie kept aside: where it was in the list, and its object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aside {
    pub index: usize,
    pub movie: u64,
}

/// Why the list was not changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("the game's draw list is not this build's")]
    Build,
    #[error("the game's draw list is not laid out as expected")]
    List,
    #[error("the game faulted while the list was read")]
    Fault,
}

/// `items` without the movies `named` picks, and those taken, in their order.
pub fn take_out(items: &[u64], named: impl Fn(u64) -> bool) -> (Vec<u64>, Vec<Aside>) {
    let mut kept = Vec::with_capacity(items.len());
    let mut taken = Vec::new();
    for (index, &movie) in items.iter().enumerate() {
        if named(movie) {
            taken.push(Aside { index, movie });
        } else {
            kept.push(movie);
        }
    }
    (kept, taken)
}

/// `items` with `aside` put back where each was, in the old order, as far as `capacity` lets;
/// the ones that did not fit. A movie already in the list is not put back twice.
pub fn put_back(items: &[u64], aside: &[Aside], capacity: usize) -> (Vec<u64>, Vec<Aside>) {
    let mut list = items.to_vec();
    let mut left = Vec::new();
    let mut order = aside.to_vec();
    order.sort_by_key(|aside| aside.index);
    for aside in order {
        if list.contains(&aside.movie) {
            continue;
        }
        if list.len() >= capacity {
            left.push(aside);
            continue;
        }
        list.insert(aside.index.min(list.len()), aside.movie);
    }
    (list, left)
}

/// Whether this build's unregister names the list, its lock and its functions as here.
pub fn same_build(image: &Image) -> bool {
    image.read::<{ UNREGISTER_ENTRY.len() }>(image.at(UNREGISTER)) == Some(UNREGISTER_ENTRY)
        && image.read::<{ UNREGISTER_END.len() }>(image.at(UNREGISTER_END_AT))
            == Some(UNREGISTER_END)
}

/// The name of `item` when it is a UI movie.
pub fn movie_name(image: &Image, item: u64) -> Option<String> {
    if image.read_u64(item)? != image.at(MOVIE_VTABLE) {
        return None;
    }
    let name = image
        .read_u64(item + MOVIE_NAME)
        .filter(|at| *at >= LOWEST_ADDRESS)?;
    let mut bytes = [0u8; MAX_NAME];
    let mut length = 0;
    while length < MAX_NAME {
        let Some([byte]) = image.read::<1>(name + length as u64) else {
            return None;
        };
        if byte == 0 {
            break;
        }
        bytes[length] = byte;
        length += 1;
    }
    std::str::from_utf8(&bytes[..length])
        .ok()
        .map(str::to_owned)
}

/// The list's capacity and items, read whole, or `None` when it is not laid out as expected.
fn read_list(image: &Image) -> Option<(u32, Vec<u64>)> {
    let list = image.at(DRAW_LIST);
    let capacity = image.read_u32(list + CAPACITY)?;
    let count = image.read_u32(list + COUNT)?;
    if count > capacity || count > MAX_MOVIES {
        return None;
    }
    if count == 0 {
        return Some((capacity, Vec::new()));
    }
    let array = image
        .read_u64(list + ITEMS)
        .filter(|at| HEAP.contains(at))?;
    let mut bytes = vec![0u8; count as usize * POINTER as usize];
    if !image.read_into(array, &mut bytes) {
        return None;
    }
    let items = bytes
        .chunks_exact(POINTER as usize)
        .map(|item| u64::from_le_bytes(item.try_into().unwrap_or_default()))
        .collect();
    Some((capacity, items))
}

/// Write `items` over the list's array and count; `false` when its memory cannot be written.
///
/// # Safety
/// Under the list's lock; `items` no longer than the capacity read under it.
unsafe fn write_list(image: &Image, items: &[u64]) -> bool {
    let list = image.at(DRAW_LIST);
    let Some(array) = image.read_u64(list + ITEMS).filter(|at| HEAP.contains(at)) else {
        return items.is_empty();
    };
    let end = array + items.len() as u64 * POINTER;
    if !crate::memory::writable(list + COUNT)
        || (!items.is_empty() && !crate::memory::writable(end - 1))
    {
        return false;
    }
    // SAFETY: the caller holds the lock, the array holds at least `items.len()` pointers (its
    // capacity), and both ends were just found writable.
    unsafe {
        for (index, &item) in items.iter().enumerate() {
            std::ptr::write_volatile((array as *mut u64).add(index), item);
        }
        std::ptr::write_volatile((list + COUNT) as *mut u32, items.len() as u32);
    }
    true
}

/// What runs under the list's lock: the game's enter and leave, and the edit.
struct Locked<'a> {
    enter: u64,
    leave: u64,
    lock: u64,
    edit: &'a mut dyn FnMut(),
}

unsafe extern "C" fn locked(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Locked` on `under_lock`'s stack, its functions the game's.
    unsafe {
        let call = &mut *argument.cast::<Locked>();
        let enter: unsafe extern "C" fn(u64) = std::mem::transmute(call.enter as usize);
        let leave: unsafe extern "C" fn(u64) = std::mem::transmute(call.leave as usize);
        enter(call.lock);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (call.edit)()));
        leave(call.lock);
    }
}

/// Run `edit` with the list's lock held.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope; `edit` reads through the
/// runtime's guarded reads only and writes only through [`write_list`].
unsafe fn under_lock(image: &Image, edit: &mut dyn FnMut()) -> Result<(), Missing> {
    if !same_build(image) {
        return Err(Missing::Build);
    }
    let mut call = Locked {
        enter: image.at(LOCK_ENTER),
        leave: image.at(LOCK_LEAVE),
        lock: image.at(DRAW_LOCK),
        edit,
    };
    // SAFETY: the caller's promise; `call` lives on this frame through the call.
    unsafe { crate::guard::call(locked, (&raw mut call).cast()) }.map_err(|_| Missing::Fault)
}

/// The names of the movies the game draws now, in the list's order.
///
/// # Safety
/// As [`under_lock`].
pub unsafe fn names(image: &Image) -> Result<Vec<String>, Missing> {
    let mut found = None;
    // SAFETY: the caller's promise; the edit only reads.
    unsafe {
        under_lock(image, &mut || {
            found = read_list(image).map(|(_, items)| {
                items
                    .iter()
                    .filter_map(|&item| movie_name(image, item))
                    .collect()
            });
        })
    }?;
    found.ok_or(Missing::List)
}

/// Take the movies named `name` out of the list; the ones taken.
///
/// # Safety
/// As [`under_lock`].
pub unsafe fn hide(image: &Image, name: &str) -> Result<Vec<Aside>, Missing> {
    let mut outcome = Err(Missing::List);
    // SAFETY: the caller's promise; the list is written with the lock held.
    unsafe {
        under_lock(image, &mut || {
            let Some((_, items)) = read_list(image) else {
                return;
            };
            let named = |item| movie_name(image, item).is_some_and(|movie| movie == name);
            let (kept, taken) = take_out(&items, named);
            outcome = if taken.is_empty() || write_list(image, &kept) {
                Ok(taken)
            } else {
                Err(Missing::List)
            };
        })
    }?;
    outcome
}

/// Put `aside` back, each where it was; the ones that are kept aside still (no room, or the list
/// unreadable). A movie whose object is no longer a movie named `name` is dropped: the game
/// freed it.
///
/// # Safety
/// As [`under_lock`].
pub unsafe fn show(image: &Image, name: &str, aside: &[Aside]) -> Result<Vec<Aside>, Missing> {
    let mut outcome = Err(Missing::List);
    // SAFETY: the caller's promise; the list is written with the lock held.
    unsafe {
        under_lock(image, &mut || {
            let Some((capacity, items)) = read_list(image) else {
                return;
            };
            let alive: Vec<Aside> = aside
                .iter()
                .copied()
                .filter(|aside| movie_name(image, aside.movie).is_some_and(|movie| movie == name))
                .collect();
            let (list, left) = put_back(&items, &alive, capacity as usize);
            outcome = if write_list(image, &list) {
                Ok(left)
            } else {
                Err(Missing::List)
            };
        })
    }?;
    outcome
}

/// The player's settings: an object at `[SETTINGS_HOLDER] + SETTINGS_OBJECT`, whose vtable slot
/// [`SETTINGS_SLOT`] ([`SETTINGS_BLOCK_FUNCTION`]: `lea rax,[rcx+0x848]; ret`) gives the block
/// that holds the minimap's setting at [`MINIMAP_SETTING`] (u32).
pub const SETTINGS_HOLDER: u64 = 0xAAD_3CE0;
const SETTINGS_OBJECT: u64 = 0x8;
const SETTINGS_SLOT: u64 = 0x48;
pub const SETTINGS_BLOCK_FUNCTION: u64 = 0x507_3A10;
const SETTINGS_BLOCK: u64 = 0x848;
pub const MINIMAP_SETTING: u64 = 0x330;
/// The setting's value for "off" (to confirm in the game: 0 always on, 1 dynamic, 2 off).
pub const MINIMAP_OFF: u32 = 2;

/// The player's minimap setting, when the settings are where this build keeps them.
pub fn minimap_setting(image: &Image) -> Option<u32> {
    let holder = image
        .read_u64(image.at(SETTINGS_HOLDER))
        .filter(|at| HEAP.contains(at))?;
    let object = image
        .read_u64(holder + SETTINGS_OBJECT)
        .filter(|at| HEAP.contains(at))?;
    let vtable = image.read_u64(object)?;
    if image.read_u64(vtable + SETTINGS_SLOT)? != image.at(SETTINGS_BLOCK_FUNCTION) {
        return None;
    }
    image.read_u32(object + SETTINGS_BLOCK + MINIMAP_SETTING)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Movies 0x10.. by index; `hud` are those of `huds`.
    fn list(count: u64) -> Vec<u64> {
        (0..count).map(|index| 0x10 + index * 0x10).collect()
    }

    #[test]
    fn taken_out_and_put_back_in_the_old_order() {
        let items = list(6);
        let huds = [items[1], items[4]];
        let (kept, aside) = take_out(&items, |item| huds.contains(&item));
        assert_eq!(kept, [items[0], items[2], items[3], items[5]]);
        assert_eq!(
            aside,
            [
                Aside {
                    index: 1,
                    movie: items[1]
                },
                Aside {
                    index: 4,
                    movie: items[4]
                }
            ]
        );
        let (back, left) = put_back(&kept, &aside, 12);
        assert_eq!(back, items);
        assert!(left.is_empty());
    }

    #[test]
    fn put_back_keeps_the_capacity_and_new_movies() {
        let items = list(4);
        let (mut kept, aside) = take_out(&items, |item| item == items[0] || item == items[3]);
        // The game registered a movie meanwhile, at the end.
        kept.push(0x999);
        let (back, left) = put_back(&kept, &aside, 4);
        assert_eq!(back, [items[0], items[1], items[2], 0x999]);
        assert_eq!(
            left,
            [Aside {
                index: 3,
                movie: items[3]
            }],
            "no room for the last"
        );
        // One already back is not put back twice.
        let (again, _) = put_back(&back, &aside[..1], 8);
        assert_eq!(again, back);
    }

    #[test]
    fn nothing_named_leaves_the_list_as_it_is() {
        let items = list(3);
        let (kept, aside) = take_out(&items, |_| false);
        assert_eq!(kept, items);
        assert!(aside.is_empty());
    }

    #[test]
    fn the_unregister_names_the_list_lock_and_functions() {
        let target = |at: u64, bytes: &[u8], offset: usize, length: u64| {
            let displacement = i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            (at + offset as u64 + length).wrapping_add_signed(i64::from(displacement))
        };
        // The displacements: the `lea` at 12, the `call` at 17, the `mov edi` at 23; at the end
        // the `lea` at 3 and the `jmp` at 14. Each counts from the end of its instruction.
        assert_eq!(target(UNREGISTER, &UNREGISTER_ENTRY, 12, 4), DRAW_LOCK);
        assert_eq!(target(UNREGISTER, &UNREGISTER_ENTRY, 17, 4), LOCK_ENTER);
        assert_eq!(
            target(UNREGISTER, &UNREGISTER_ENTRY, 23, 4),
            DRAW_LIST + COUNT
        );
        assert_eq!(target(UNREGISTER_END_AT, &UNREGISTER_END, 3, 4), DRAW_LOCK);
        assert_eq!(
            target(UNREGISTER_END_AT, &UNREGISTER_END, 14, 4),
            LOCK_LEAVE
        );
    }
}

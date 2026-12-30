// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The UI's table of data sources, and the object of the scripts behind one: the table keeps a
//! handle for it, which the game's own function follows (the scripts' collector may move the object).

use super::Unusable;
use crate::image::Image;
use crate::ui::code::{self, Code};

/// `UiHudDataProvider`: what the HUD's page reads.
const HUD: u32 = 0xC725_8F1E;
/// The classes of that object and of its `_characterSwitchData`, by the hash each class carries.
const HUD_CLASS: u32 = 0x5883_48A4;
const PART_CLASS: u32 = 0x1128_24C0;
const CLASS_HASH: u64 = 0x18;
/// Where a script object's fields start, after its class.
pub(super) const OBJECT_FIELDS: u64 = 0x8;
/// The part's place in the HUD's fields.
const PART: u64 = 24;

/// The object a handle leads to: `object(handle)`.
const OBJECT_OF: Code = Code {
    name: "the scripts' object of a handle",
    rva: 0x154_0FD0,
    bytes: "56 48 83 EC 30 85 C9 0F 84 8D 00 00 00 89 CE 48 8D 4C 24 28",
};

/// The table: how many groups it has, and the first one's address.
const GROUPS: u64 = 0x9E2_4948;
const FIRST_GROUP: u64 = 0x9E2_4950;
/// A group: a byte for each of its places (the top bit set when nobody is there), then the places.
const GROUP_BYTES: u64 = 0x190;
const PLACES: usize = 16;
const PLACE_BYTES: usize = 24;
const PLACE_SOURCE: usize = 8;
const NOBODY: u8 = 0x80;
/// More groups than this is not the table: the game has seven sources.
const MOST_GROUPS: u32 = 1024;
/// A source's handle and its object's class.
const SOURCE_HANDLE: u64 = 0x4C0;
const SOURCE_CLASS: u64 = 0x4C8;

/// Whether the functions called here are this build's.
pub(super) fn callable(image: &Image) -> bool {
    code::holds(image, &OBJECT_OF) && code::holds(image, &crate::phone::NOTIFY_FIELD)
}

/// The handle of the HUD's object.
pub(super) fn handle(image: &Image) -> Result<u32, Unusable> {
    let source = find(image, |name, _| name == HUD)?.ok_or(Unusable::NoSource)?;
    if image.read_u32(source + SOURCE_CLASS) != Some(HUD_CLASS) {
        return Err(Unusable::Layout);
    }
    handle_of(image, source).ok_or(Unusable::NoSource)
}

fn handle_of(image: &Image, source: u64) -> Option<u32> {
    let handle = image.read_u32(source + SOURCE_HANDLE);
    handle.filter(|handle| *handle != 0)
}

/// The object of `class` the scripts have given the UI, if there is one now. It may move once the lock is
/// let go, so it is not kept.
///
/// # Safety
/// Under the script native lock, on a thread of the scripts.
pub(crate) unsafe fn of_class(image: &Image, class: u32) -> Option<u64> {
    if !callable(image) {
        return None;
    }
    let is = |source: u64| image.read_u32(source + SOURCE_CLASS) == Some(class);
    let handle = handle_of(image, find(image, |_, source| is(source)).ok()??)?;
    // SAFETY: the function was checked, and the caller holds the lock.
    let object = unsafe { object_of(image, handle) };
    (object != 0 && is_of(image, object, class)).then_some(object)
}

/// The first source in the table that is `wanted`, by its name and its address.
fn find(image: &Image, wanted: impl Fn(u32, u64) -> bool) -> Result<Option<u64>, Unusable> {
    let groups = image
        .read_u32(image.at(GROUPS))
        .filter(|groups| *groups <= MOST_GROUPS)
        .ok_or(Unusable::Layout)?;
    let first = image
        .read_u64(image.at(FIRST_GROUP))
        .ok_or(Unusable::Layout)?;
    for group in 0..u64::from(groups) {
        let bytes = image
            .read::<{ GROUP_BYTES as usize }>(first + group * GROUP_BYTES)
            .ok_or(Unusable::Layout)?;
        if let Some(source) = in_group(&bytes, &wanted) {
            return Ok(Some(source));
        }
    }
    Ok(None)
}

/// The first source in a group of the table that is `wanted`, by its name and its address.
fn in_group(group: &[u8; GROUP_BYTES as usize], wanted: impl Fn(u32, u64) -> bool) -> Option<u64> {
    (0..PLACES)
        .filter(|place| group[*place] & NOBODY == 0)
        .map(|place| &group[PLACES + place * PLACE_BYTES..][..PLACE_BYTES])
        .filter_map(|place| {
            let name = u32::from_le_bytes(place[..4].try_into().ok()?);
            let source = place[PLACE_SOURCE..PLACE_SOURCE + 8].try_into().ok()?;
            Some((name, u64::from_le_bytes(source)))
        })
        .find(|(name, source)| *source != 0 && wanted(*name, *source))
        .map(|(_, source)| source)
}

/// The object behind `handle`, 0 for none.
///
/// # Safety
/// [`callable`], under the script native lock, on a thread of the scripts.
unsafe fn object_of(image: &Image, handle: u32) -> u64 {
    // SAFETY: the function was checked; it takes a handle and gives the object or nothing.
    unsafe {
        let object_of: unsafe extern "system" fn(u32) -> u64 =
            std::mem::transmute(image.at(OBJECT_OF.rva) as usize);
        object_of(handle)
    }
}

/// Whether the class of `object` is `class`.
fn is_of(image: &Image, object: u64, class: u32) -> bool {
    let of = image.read_u64(object);
    of.and_then(|of| image.read_u32(of + CLASS_HASH)) == Some(class)
}

/// The object of the switch's data, behind the HUD's `handle`.
///
/// # Safety
/// [`callable`], under the script native lock, on a thread of the scripts.
pub(super) unsafe fn part(image: &Image, handle: u32) -> Result<u64, Unusable> {
    // SAFETY: the caller's promise.
    let hud = unsafe { object_of(image, handle) };
    if hud == 0 {
        return Err(Unusable::NoSource);
    }
    let part = image
        .read_u64(hud + OBJECT_FIELDS + PART)
        .filter(|part| *part != 0)
        .ok_or(Unusable::Layout)?;
    if is_of(image, hud, HUD_CLASS) && is_of(image, part, PART_CLASS) {
        Ok(part)
    } else {
        Err(Unusable::Layout)
    }
}

/// Tell the UI that the field at `at` changed.
///
/// # Safety
/// As [`part`]; `at` is a field of an object of the UI's.
pub(super) unsafe fn told(image: &Image, at: u64) {
    // SAFETY: the function was checked; it takes the field's address.
    unsafe {
        let notify: unsafe extern "system" fn(u64) =
            std::mem::transmute(image.at(crate::phone::NOTIFY_FIELD.rva) as usize);
        notify(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_found_by_its_name_where_somebody_is() {
        let mut group = [0u8; GROUP_BYTES as usize];
        group[..PLACES].fill(NOBODY);
        let mut put = |place: usize, name: u32, source: u64| {
            let at = PLACES + place * PLACE_BYTES;
            group[at..at + 4].copy_from_slice(&name.to_le_bytes());
            group[at + PLACE_SOURCE..at + PLACE_SOURCE + 8].copy_from_slice(&source.to_le_bytes());
        };
        put(2, 0x1234_5678, 0x10);
        put(15, HUD, 0x20);
        let named = |name: u32| move |found: u32, _: u64| found == name;
        let left = in_group(&group, named(HUD));
        assert_eq!(left, None, "what is left of one that went");
        group[15] = 0x4C;
        assert_eq!(in_group(&group, named(HUD)), Some(0x20));
        assert_eq!(in_group(&group, named(0x1234_5678)), None);
        assert_eq!(in_group(&group, |_, source| source == 0x20), Some(0x20));
    }
}

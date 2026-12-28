// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The element a phone app's script just appended to a list of its data object, as the UI's
//! appended notify tells of it, before the UI reads it.
//!
//! Split from `gallery.rs`, which is ported from FasterMP's `mods/sixm/src/game_home.rs` (pull
//! request #325, by RoxiiCz).

use super::home::{
    ARRAY_ELEMENTS, ELEMENT, LIST_CHANGES, LIST_COUNT, LIST_STORAGE, OBJECT_FIELDS, WRAPPER_ITEM,
};
use super::{class_of, put32, word, word32};
use crate::image::LOWEST_ADDRESS;

/// The most elements a list of an app is believed to have.
const MOST_ELEMENTS: u32 = 256;

/// The last element of a list, just appended.
pub(super) struct Appended {
    /// The list and its change counter.
    list: usize,
    changes: u32,
    /// The element's place in the list.
    pub at: u32,
    /// The item's class and its fields.
    pub class: u32,
    pub fields: usize,
}

impl Appended {
    /// The element the notify of the list field `field` tells of.
    pub(super) fn read(field: usize) -> Option<Appended> {
        let object = |at: usize| word(at).filter(|&found| found as u64 >= LOWEST_ADDRESS);
        let list = object(field)?;
        let (count, changes) = (word32(list + LIST_COUNT)?, word32(list + LIST_CHANGES)?);
        if count == 0 || count > MOST_ELEMENTS {
            return None;
        }
        let at = count - 1;
        let storage = object(list + LIST_STORAGE)?;
        let wrapper = object(storage + ARRAY_ELEMENTS + at as usize * ELEMENT)?;
        let item = object(wrapper + WRAPPER_ITEM)?;
        Some(Appended {
            list,
            changes,
            at,
            class: class_of(item)?,
            fields: item + OBJECT_FIELDS,
        })
    }

    /// Out again, as if never appended: count and change counter set back (it stays in the
    /// array, alive, until the script's next append takes its place).
    pub(super) fn take_out(&self) {
        put32(self.list + LIST_COUNT, self.at);
        put32(self.list + LIST_CHANGES, self.changes.wrapping_sub(1));
    }
}

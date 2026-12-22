// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/pause_tab.rs` (the first list known by its Settings entry, and
// which entry is the Store's). Changed by the ROME VI contributors, 2026: the Store's words are
// not written over in the game's text table; the lookup answers ours while a server wants them,
// so there is nothing to put back.

//! The game's own Store entry in the pause menu's first list, with other words.
//!
//! The entry's label is learned when the game attaches the menu's page: the list is the one whose
//! sixth entry is Settings, and its third is the Store. While a server wants other words, the
//! game's text lookup answers them for that label, and the game's own when it no longer does.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::memory::Memory;
use super::model;
use super::tree;
use crate::image::Image;

/// The label of the Settings entry, and its place in the list.
const SETTINGS_LABEL: u32 = 0x2226_FB22;
const SETTINGS_PLACE: u32 = 5;
/// The Store's place.
const STORE_PLACE: u32 = 2;

/// The Store's label, once it was learned.
static LABEL: AtomicU32 = AtomicU32::new(0);
/// A server wants other words for it.
static RENAMED: AtomicBool = AtomicBool::new(false);
/// The list was seen, and is not as it should be: the entry is left alone.
static UNKNOWN: AtomicBool = AtomicBool::new(false);

/// Whether the Store's entry can be given other words, as far as is known.
pub fn supported() -> bool {
    super::pages::supported() && !UNKNOWN.load(Ordering::Relaxed)
}

/// Give the Store's entry these words, or its own again. The tick's alone, once our texts have
/// hashes ([`super::pages::ready`]).
pub fn rename_store(words: Option<&str>) {
    if let Some(words) = words {
        model::write_store(words);
    }
    RENAMED.store(words.is_some(), Ordering::Release);
}

/// The entry the lookup answers for `hash`, while it is the Store's label and other words are
/// wanted.
pub(super) fn answer(hash: u32) -> Option<usize> {
    if !RENAMED.load(Ordering::Acquire) || LABEL.load(Ordering::Relaxed) != hash {
        return None;
    }
    model::store_entry()
}

/// A page is attached: learn the Store's label from it, when it is the pause menu's and the label
/// is not known yet. On the game's UI thread.
pub(super) fn attached(image: &Image, root: u64) {
    if !RENAMED.load(Ordering::Acquire) || LABEL.load(Ordering::Relaxed) != 0 {
        return;
    }
    match store_label(image, image.at(0), root) {
        List::Another => {}
        List::Store(label) => LABEL.store(label, Ordering::Release),
        List::Changed => UNKNOWN.store(true, Ordering::Relaxed),
    }
}

/// What a page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// Not the pause menu's first page.
    Another,
    /// The first page, with the Store's label.
    Store(u32),
    /// It has the Settings entry, but not where it should be.
    Changed,
}

fn store_label(memory: &impl Memory, base: u64, root: u64) -> List {
    let mut above = [tree::Widget::default(); tree::DEEPEST];
    let mut entry = None;
    let mut settings = false;
    tree::walk(memory, base, root, &mut |widget| {
        above[widget.depth] = *widget;
        if !settings && widget.label == SETTINGS_LABEL {
            settings = true;
            // The entry is the widget above the label that is one of many: its list's sixth.
            entry = above[..=widget.depth]
                .windows(2)
                .rev()
                .find(|pair| pair[0].children > SETTINGS_PLACE)
                .map(|pair| pair[1]);
        }
    });
    if !settings {
        return List::Another;
    }
    let Some(entry) = entry.filter(|entry| entry.index == SETTINGS_PLACE) else {
        return List::Changed;
    };
    let mut store = None;
    tree::walk(memory, base, entry.parent, &mut |widget| {
        if widget.parent == entry.parent && widget.index == STORE_PLACE {
            store = Some(*widget);
        }
    });
    store
        .and_then(|store| tree::label(memory, base, store.at, |_| true))
        .filter(|&label| label != SETTINGS_LABEL)
        .map_or(List::Changed, List::Store)
}

#[cfg(test)]
mod tests {
    use super::super::code::TEXT_CLASS;
    use super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const ROOT: u64 = 0x10_0000;
    const LIST: u64 = 0x20_0000;
    /// The toolkit's plain container, and where a container keeps its children.
    const CONTAINER_CLASS: u64 = 0x631_0470;
    const CHILDREN: u64 = 0x16C;
    const CHILD_ARRAY: u64 = 0x170;
    const LABEL_AT: u64 = 0x198;

    fn container(memory: &mut Made, at: u64, children: &[u64]) {
        memory.put_u64(at, BASE + CONTAINER_CLASS);
        memory.put_u32(at + CHILDREN, children.len() as u32);
        memory.put_u64(at + CHILD_ARRAY, at + 0x800);
        for (index, child) in children.iter().enumerate() {
            memory.put_u64(at + 0x800 + index as u64 * 8, *child);
        }
    }

    /// A page with a list of entries with these labels.
    fn page(labels: &[u32]) -> Made {
        let mut memory = Made::default();
        let entry = |index: usize| 0x30_0000 + index as u64 * 0x1_0000;
        let entries: Vec<u64> = (0..labels.len()).map(entry).collect();
        container(&mut memory, ROOT, &[LIST]);
        container(&mut memory, LIST, &entries);
        for (index, label) in labels.iter().enumerate() {
            let text = entry(index) + 0x4000;
            container(&mut memory, entry(index), &[text]);
            memory.put_u64(text, BASE + TEXT_CLASS);
            memory.put_u32(text + LABEL_AT, *label);
        }
        memory
    }

    #[test]
    fn the_store_is_the_third_of_the_list_whose_sixth_is_settings() {
        let label = |labels: &[u32]| store_label(&page(labels), BASE, ROOT);
        assert_eq!(label(&[1, 2, 3, 4, 5, SETTINGS_LABEL, 7]), List::Store(3));
        assert_eq!(label(&[1, 2, 3, 4, 5, 6, 7]), List::Another);
        assert_eq!(label(&[1, 2, 3, 4, SETTINGS_LABEL, 6, 7]), List::Changed);
        assert_eq!(label(&[SETTINGS_LABEL, 2]), List::Changed);
        assert_eq!(label(&[1, 2, 0, 4, 5, SETTINGS_LABEL]), List::Changed);
    }
}

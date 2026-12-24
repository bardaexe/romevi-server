// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/pause_tab.rs` (the walk of the widget tree). Changed by the
// ROME VI contributors, 2026: it reads only, calls nothing of the game, and hands every widget to
// the caller; its depth, its width and the widgets it visits are bounded, a widget inside itself
// is not followed, and a widget's name is read where the layout's is kept.

//! The widgets of a page, read from its root while the game attaches it.

use super::code::{TEXT_CLASS, TEXT_DERIVED_CLASS};
use super::memory::Memory;

/// A widget's children: how many, and the array of pointers to them.
const CHILDREN: u64 = 0x16C;
const CHILD_ARRAY: u64 = 0x170;
/// Two hashes in a widget: its name's in the layout file (in a memory dump of this build, 3366 of
/// 3402 widgets have the name of one in a layout file there), and its list's own name for it.
pub(super) const NAME: u64 = 0x134;
const LIST_ID: u64 = 0x84;
/// A text widget's label.
const LABEL: u64 = 0x198;
/// The bytes of a pointer in the array.
const POINTER: u64 = 8;

/// How deep and how wide a tree is followed, and how many widgets are visited in all.
pub const DEEPEST: usize = 14;
const WIDEST: u32 = 256;
pub const MOST_WIDGETS: usize = 1024;

/// Where the image keeps its virtual tables, from its base.
const TABLES: std::ops::Range<u64> = 0x5F4_1000..0x67E_2000;

/// One widget of a tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Widget {
    pub at: u64,
    pub parent: u64,
    /// 0 for the root, and its place among its parent's children.
    pub depth: usize,
    pub index: u32,
    /// Its virtual table, from the image base.
    pub class: u64,
    pub name: u32,
    pub list_id: u32,
    pub children: u32,
    /// The label of a text widget, 0 for any other.
    pub label: u32,
}

/// The class of the widget at `at`, when a virtual table of the image is there.
pub fn class(memory: &impl Memory, base: u64, at: u64) -> Option<u64> {
    let table = memory.pointer(at)?.checked_sub(base)?;
    TABLES.contains(&table).then_some(table)
}

/// Hand every widget under `root` to `visit`, each before its children. Allocates nothing.
/// How many were visited.
pub fn walk(memory: &impl Memory, base: u64, root: u64, visit: &mut impl FnMut(&Widget)) -> usize {
    let mut walk = Walk {
        memory,
        base,
        above: [0; DEEPEST],
        visited: 0,
    };
    walk.step(root, 0, 0, 0, visit);
    walk.visited
}

struct Walk<'a, M: Memory> {
    memory: &'a M,
    base: u64,
    /// The widgets the walk is inside.
    above: [u64; DEEPEST],
    visited: usize,
}

impl<M: Memory> Walk<'_, M> {
    fn step(
        &mut self,
        at: u64,
        parent: u64,
        depth: usize,
        index: u32,
        visit: &mut impl FnMut(&Widget),
    ) {
        if depth >= DEEPEST || self.visited >= MOST_WIDGETS || self.above[..depth].contains(&at) {
            return;
        }
        let Some(class) = class(self.memory, self.base, at) else {
            return;
        };
        self.visited += 1;
        let text = class == TEXT_CLASS || class == TEXT_DERIVED_CLASS;
        let array = self.memory.pointer(at + CHILD_ARRAY).filter(|_| !text);
        let children = array
            .and_then(|_| self.memory.u32(at + CHILDREN))
            .filter(|&children| children <= WIDEST)
            .unwrap_or(0);
        let hash = |offset: u64| self.memory.u32(at + offset).unwrap_or(0);
        visit(&Widget {
            at,
            parent,
            depth,
            index,
            class,
            name: hash(NAME),
            list_id: hash(LIST_ID),
            children,
            label: if text { hash(LABEL) } else { 0 },
        });
        let Some(array) = array else { return };
        self.above[depth] = at;
        for child in 0..children {
            if let Some(widget) = self.memory.pointer(array + u64::from(child) * POINTER) {
                self.step(widget, at, depth + 1, child, visit);
            }
        }
    }
}

/// The first text label under `root` that `wanted` takes.
pub fn label(
    memory: &impl Memory,
    base: u64,
    root: u64,
    wanted: impl Fn(u32) -> bool,
) -> Option<u32> {
    let mut found = None;
    walk(memory, base, root, &mut |widget| {
        if found.is_none() && widget.label != 0 && wanted(widget.label) {
            found = Some(widget.label);
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    /// The toolkit's plain container.
    const CONTAINER_CLASS: u64 = 0x631_0470;

    fn widget(memory: &mut Made, at: u64, class: u64, children: &[u64]) {
        let array = at + 0x1000;
        memory.put_u64(at, BASE + class);
        memory.put_u32(at + CHILDREN, children.len() as u32);
        memory.put_u64(at + CHILD_ARRAY, array);
        for (index, child) in children.iter().enumerate() {
            memory.put_u64(array + index as u64 * POINTER, *child);
        }
    }

    fn text(memory: &mut Made, at: u64, label: u32) {
        memory.put_u64(at, BASE + TEXT_CLASS);
        memory.put_u32(at + LABEL, label);
    }

    fn seen(memory: &Made, root: u64) -> Vec<(u64, usize)> {
        let mut out = Vec::new();
        walk(memory, BASE, root, &mut |widget| {
            out.push((widget.at, widget.depth));
        });
        out
    }

    #[test]
    fn every_widget_is_visited_before_its_children() {
        let mut memory = Made::default();
        widget(&mut memory, 0x20000, CONTAINER_CLASS, &[0x30000, 0x40000]);
        widget(&mut memory, 0x30000, CONTAINER_CLASS, &[0x50000]);
        text(&mut memory, 0x40000, 7);
        text(&mut memory, 0x50000, 9);
        assert_eq!(
            seen(&memory, 0x20000),
            [(0x20000, 0), (0x30000, 1), (0x50000, 2), (0x40000, 1)]
        );
        assert_eq!(label(&memory, BASE, 0x20000, |label| label == 7), Some(7));
        assert_eq!(label(&memory, BASE, 0x20000, |_| true), Some(9));
        assert_eq!(label(&memory, BASE, 0x20000, |label| label == 8), None);
    }

    #[test]
    fn a_widget_inside_itself_ends_there() {
        let mut memory = Made::default();
        widget(&mut memory, 0x20000, CONTAINER_CLASS, &[0x30000]);
        widget(&mut memory, 0x30000, CONTAINER_CLASS, &[0x20000, 0x30000]);
        assert_eq!(seen(&memory, 0x20000), [(0x20000, 0), (0x30000, 1)]);
    }

    #[test]
    fn a_tree_too_deep_is_cut() {
        let mut memory = Made::default();
        let at = |level: u64| 0x20000 + level * 0x10000;
        for level in 0..40 {
            widget(&mut memory, at(level), CONTAINER_CLASS, &[at(level + 1)]);
        }
        assert_eq!(seen(&memory, at(0)).len(), DEEPEST);
    }

    #[test]
    fn what_is_no_widget_is_passed_over() {
        let mut memory = Made::default();
        widget(&mut memory, 0x20000, CONTAINER_CLASS, &[0x30000, 0x40000]);
        memory.put_u64(0x30000, BASE + 0x1000); // code, not a virtual table
        text(&mut memory, 0x40000, 7);
        assert_eq!(seen(&memory, 0x20000), [(0x20000, 0), (0x40000, 1)]);
        assert!(seen(&memory, 0x99_0000).is_empty());
    }
}

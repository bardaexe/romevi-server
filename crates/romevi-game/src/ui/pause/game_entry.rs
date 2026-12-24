// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own Game entry in the pause menu's first list, left out while the player is on a
//! server: behind it are saving, loading and starting a story, and ending the game.
//!
//! The menu's page is one layout file (`SCRN_PauseMenu`), made anew each time the menu opens. Its
//! first list is a stack of six rows; the second, `PREFAB_List_Item_Game`, opens the page's other
//! list with Save Game, Load Game, New Game and Exit Game, and nothing else in the page or in the
//! menu's state machine leads there. The game leaves a row of this list out by itself: the
//! layout ties the Store row's `Visible` to whether there are offers. The same property is set
//! here, by the game's own setter, on the Game row, just before the page's widgets are attached:
//! the row then takes no room and no focus. The page is not kept, so off a server the next
//! opening has the row again. Read in the game's layout files and code, and the widgets' fields in
//! a memory dump; not seen in the game.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use super::code::SLOT;
use super::memory::Memory;
use super::pages;
use super::tree;
use crate::image::Image;
use crate::ui::code::{self, Code};

/// `(widget, visible)`: the setter of the layout's `Visible`. It keeps the value, tells what is
/// tied to it (by the property's hash, 0xE1A806A2), and has the lists above laid out again.
const SET_VISIBLE: Code = Code {
    name: "a widget shown or hidden",
    rva: 0xB8_44A0,
    bytes: "56 48 83 EC 20 38 91 54 01 00 00 75 06 48 83 C4 20 5E C3 88 91 54 01 00 00 BA A2 06 A8 E1",
};

/// The names in the layout, as the game hashes them: the page (`SCRN_PauseMenu`), its first list
/// (`STACK_Navigation_Root_Index`) and the row (`PREFAB_List_Item_Game`).
const PAGE: u32 = 0x0EFA_3D24;
const LIST: u32 = 0x2482_E34C;
const ROW: u32 = 0x1E3F_2B00;
/// The row's label, "Game" in English (`PM_INDX_GAME`).
const ROW_LABEL: u32 = 0xA08A_BCF1;

/// A widget's parent.
const PARENT: u64 = 0x70;
/// How far up a widget's stage is looked for.
const MOST_ABOVE: usize = 64;
/// The class at the top of every widget that is on screen or about to be. The setter asks the top
/// widget for its keeper of dirty widgets, and only a stage has one: [`STAGE_KEEPER`], which its
/// function [`KEEPER_SLOT`] answers.
const STAGE_CLASS: u64 = 0x631_0BD0;
const STAGE_KEEPER: u64 = 0x1E8;
const KEEPER_SLOT: u64 = 54;
const GET_KEEPER: u64 = 0x76_BFB0;

/// The player is on a server.
static LEAVE_OUT: AtomicBool = AtomicBool::new(false);
/// The setter and the stage are where they should be, and the menu's hooks are in.
static READY: AtomicBool = AtomicBool::new(false);
/// What came of the last opening, for the log ([`News`]); 0: nothing new.
static NEWS: AtomicU8 = AtomicU8::new(0);

/// What came of an opening of the menu on a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum News {
    /// The entry was left out.
    LeftOut = 1,
    /// The page has no such row where it should be: nothing was touched.
    AnotherList = 2,
    /// The page is on no stage yet: nothing was touched.
    NoStage = 3,
}

/// Get ready to leave the entry out. `Err` says why it stays.
///
/// To be called once, while the runtime attaches the framework, after [`pages::install`].
pub fn install(image: &Image) -> Result<(), &'static str> {
    if !pages::supported() {
        return Err("the pause menu's hooks are not in");
    }
    if !code::holds(image, &SET_VISIBLE) {
        return Err("the function that hides a widget is not where it is expected");
    }
    if !stage_holds(image, image.at(0)) {
        return Err("the class of the game's stages is not as it should be");
    }
    READY.store(true, Ordering::Release);
    Ok(())
}

/// Whether the entry is left out of the menu from its next opening on.
pub fn leave_out(on: bool) {
    LEAVE_OUT.store(on, Ordering::Release);
}

/// What came of the last opening on a server, once.
pub fn news() -> Option<News> {
    let last = NEWS.swap(0, Ordering::AcqRel);
    [News::LeftOut, News::AnotherList, News::NoStage]
        .into_iter()
        .find(|news| *news as u8 == last)
}

/// A page's widgets are about to be attached: when it is the pause menu's and the player is on a
/// server, its Game row is hidden. On the game's UI thread.
pub(super) fn attached(image: &Image, root: u64) {
    if !LEAVE_OUT.load(Ordering::Acquire) || !READY.load(Ordering::Acquire) {
        return;
    }
    let news = match find(image, image.at(0), root) {
        Row::AnotherPage => return,
        Row::Missing => News::AnotherList,
        Row::OffStage => News::NoStage,
        Row::Found(row) => {
            // SAFETY: the game's own setter, checked by its bytes, on the game's UI thread, with a
            // widget of the page the game is attaching now; the widget is under a stage, whose
            // keeper the setter asks for.
            unsafe {
                let set: unsafe extern "C" fn(u64, u8) =
                    std::mem::transmute(image.at(SET_VISIBLE.rva) as usize);
                set(row, u8::from(false));
            }
            News::LeftOut
        }
    };
    NEWS.store(news as u8, Ordering::Release);
}

/// The Game row of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// The page is not the pause menu's.
    AnotherPage,
    /// It is, without that row in its first list.
    Missing,
    /// The row is there, but the page is under no stage.
    OffStage,
    /// The row's widget, which can be hidden.
    Found(u64),
}

fn find(memory: &impl Memory, base: u64, root: u64) -> Row {
    // One read for every other page the game attaches.
    if memory.u32(root + tree::NAME) != Some(PAGE) {
        return Row::AnotherPage;
    }
    let mut list = None;
    let mut row = None;
    tree::walk(memory, base, root, &mut |widget| {
        if list.is_none() && widget.name == LIST {
            list = Some(widget.at);
        }
        if row.is_none() && widget.name == ROW && list == Some(widget.parent) {
            row = Some(widget.at);
        }
    });
    let is_game = |label| label == ROW_LABEL;
    match row.filter(|&row| tree::label(memory, base, row, is_game).is_some()) {
        None => Row::Missing,
        Some(row) if on_stage(memory, base, row) => Row::Found(row),
        Some(_) => Row::OffStage,
    }
}

/// Whether a stage that keeps its dirty widgets is above `widget`.
fn on_stage(memory: &impl Memory, base: u64, widget: u64) -> bool {
    let mut top = widget;
    for _ in 0..MOST_ABOVE {
        match memory.u64(top + PARENT) {
            Some(0) => {
                return memory.u64(top) == Some(base + STAGE_CLASS)
                    && memory.pointer(top + STAGE_KEEPER).is_some();
            }
            Some(parent) => top = parent,
            None => return false,
        }
    }
    false
}

/// Whether the stage's class answers its keeper with the function that was read.
fn stage_holds(memory: &impl Memory, base: u64) -> bool {
    memory.u64(base + STAGE_CLASS + KEEPER_SLOT * SLOT) == Some(base + GET_KEEPER)
}

#[cfg(test)]
mod tests {
    use super::super::code::TEXT_CLASS;
    use super::super::memory::Made;
    use super::*;

    const BASE: u64 = 0x1_4000_0000;
    const STAGE: u64 = 0x10_0000;
    const ROOT: u64 = 0x20_0000;
    const FIRST: u64 = 0x30_0000;
    const OTHER: u64 = 0x40_0000;
    /// The toolkit's plain container, where a container keeps its children, and a text its label.
    const CONTAINER_CLASS: u64 = 0x631_0470;
    const CHILDREN: u64 = 0x16C;
    const CHILD_ARRAY: u64 = 0x170;
    const LABEL_AT: u64 = 0x198;
    /// Between two made rows, and from a row to its text.
    const ROW_STEP: u64 = 0x1_0000;
    const TEXT_AT: u64 = 0x4000;
    /// Names and labels of the game's other rows.
    const MAP_ROW: u32 = 0x1111_1111;
    const MAP_LABEL: u32 = 0x8860_E613;

    fn widget(memory: &mut Made, at: u64, parent: u64, name: u32, children: &[u64]) {
        memory.put_u64(at, BASE + CONTAINER_CLASS);
        memory.put_u64(at + PARENT, parent);
        memory.put_u32(at + tree::NAME, name);
        memory.put_u32(at + CHILDREN, children.len() as u32);
        memory.put_u64(at + CHILD_ARRAY, at + 0x800);
        for (index, child) in children.iter().enumerate() {
            memory.put_u64(at + 0x800 + index as u64 * SLOT, *child);
        }
    }

    /// A list of rows, each with its name and its text's label. Where its rows are.
    fn list(memory: &mut Made, at: u64, name: u32, rows: &[(u32, u32)]) -> Vec<u64> {
        let places: Vec<u64> = (1..=rows.len() as u64)
            .map(|index| at + index * ROW_STEP)
            .collect();
        widget(memory, at, ROOT, name, &places);
        for (&row, &(name, label)) in places.iter().zip(rows) {
            let text = row + TEXT_AT;
            widget(memory, row, at, name, &[text]);
            memory.put_u64(text, BASE + TEXT_CLASS);
            memory.put_u64(text + PARENT, row);
            memory.put_u32(text + LABEL_AT, label);
        }
        places
    }

    /// The menu's page on a stage: `rows` in its first list, and its other list, whose heading
    /// says "Game" too. Where the first list's rows are.
    fn page(memory: &mut Made, rows: &[(u32, u32)]) -> Vec<u64> {
        memory.put_u64(STAGE, BASE + STAGE_CLASS);
        memory.put_u64(STAGE + PARENT, 0);
        memory.put_u64(STAGE + STAGE_KEEPER, STAGE - 0x18);
        widget(memory, ROOT, STAGE, PAGE, &[FIRST, OTHER]);
        list(memory, OTHER, 0x2222_2222, &[(0x3333_3333, ROW_LABEL)]);
        list(memory, FIRST, LIST, rows)
    }

    #[test]
    fn the_game_row_is_found_by_its_names_and_its_label() {
        let mut memory = Made::default();
        let rows = page(&mut memory, &[(MAP_ROW, MAP_LABEL), (ROW, ROW_LABEL)]);
        assert_eq!(find(&memory, BASE, ROOT), Row::Found(rows[1]));
    }

    #[test]
    fn a_row_that_is_not_as_it_should_be_is_left_alone() {
        for rows in [
            &[(MAP_ROW, MAP_LABEL)][..],
            &[(MAP_ROW, MAP_LABEL), (ROW, MAP_LABEL)],
            &[(MAP_ROW, ROW_LABEL)],
        ] {
            let mut memory = Made::default();
            page(&mut memory, rows);
            assert_eq!(find(&memory, BASE, ROOT), Row::Missing, "{rows:X?}");
        }
        // A row of that name in another list.
        let mut memory = Made::default();
        page(&mut memory, &[(MAP_ROW, MAP_LABEL)]);
        list(&mut memory, OTHER, 0x2222_2222, &[(ROW, ROW_LABEL)]);
        assert_eq!(find(&memory, BASE, ROOT), Row::Missing);
    }

    #[test]
    fn another_page_is_not_looked_through() {
        let mut memory = Made::default();
        page(&mut memory, &[(ROW, ROW_LABEL)]);
        memory.put_u32(ROOT + tree::NAME, 0x4444_4444);
        assert_eq!(find(&memory, BASE, ROOT), Row::AnotherPage);
        assert_eq!(find(&memory, BASE, 0x99_0000), Row::AnotherPage);
    }

    #[test]
    fn nothing_is_hidden_off_a_stage() {
        let made = || {
            let mut memory = Made::default();
            page(&mut memory, &[(ROW, ROW_LABEL)]);
            memory
        };
        let mut memory = made();
        memory.put_u64(ROOT + PARENT, 0);
        assert_eq!(find(&memory, BASE, ROOT), Row::OffStage, "no stage");
        let mut memory = made();
        memory.put_u64(STAGE + STAGE_KEEPER, 0);
        assert_eq!(find(&memory, BASE, ROOT), Row::OffStage, "no keeper");
        let mut memory = made();
        memory.put_u64(STAGE + PARENT, ROOT);
        assert_eq!(find(&memory, BASE, ROOT), Row::OffStage, "a loop ends");
    }

    #[test]
    fn a_stage_of_another_class_is_refused() {
        let mut memory = Made::default();
        let slot = BASE + STAGE_CLASS + KEEPER_SLOT * SLOT;
        memory.put_u64(slot, BASE + GET_KEEPER);
        assert!(stage_holds(&memory, BASE));
        memory.put_u64(slot, BASE + GET_KEEPER + 0x10);
        assert!(!stage_holds(&memory, BASE));
        assert!(!stage_holds(&Made::default(), BASE));
    }

    #[test]
    fn what_came_of_an_opening_is_said_once() {
        for news in [News::LeftOut, News::AnotherList, News::NoStage] {
            NEWS.store(news as u8, Ordering::Release);
            assert_eq!(super::news(), Some(news));
            assert_eq!(super::news(), None);
        }
    }

    #[test]
    fn the_setter_s_pattern_is_whole_and_inside_the_image() {
        assert!(!code::runs(SET_VISIBLE.bytes).is_empty());
        let end = SET_VISIBLE.rva + code::length(SET_VISIBLE.bytes) as u64;
        assert!(end <= crate::image::MIN_IMAGE_SIZE);
    }

    /// The setter and the stage's class, checked against the image file of the supported build:
    /// set `ROMEVI_GAME_IMAGE` to its path (skipped without it, as in CI).
    #[test]
    fn the_setter_and_the_stage_are_in_the_image_file() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        /// The address the image file asks to be loaded at, which its pointers are written for.
        const PREFERRED_BASE: u64 = 0x1_4000_0000;
        let file = std::fs::read(path).expect("the image file");
        let read = |rva: u64, out: &mut [u8]| {
            code::file_bytes(&file, rva, out.len())
                .map(|bytes| out.copy_from_slice(bytes))
                .is_some()
        };
        assert!(code::matches(&SET_VISIBLE, read));
        let mut held = [0; SLOT as usize];
        assert!(read(STAGE_CLASS + KEEPER_SLOT * SLOT, &mut held));
        assert_eq!(u64::from_le_bytes(held), PREFERRED_BASE + GET_KEEPER);
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` and `mods/sixm/src/online/pause_tab.rs`
// (which functions and tables, their first bytes, and the layouts). Changed by the ROME VI
// contributors, 2026: every one was read again in the image, those only we use were added, and
// all of them are checked together, once, before the first is used.

//! The functions and tables of the pause menu and the Settings screen in this build, and where
//! the fields we read and write sit. "Read" below means read in the image's code with a
//! disassembler; nothing here claims to have been seen in the game.

use std::sync::OnceLock;

use super::memory::Memory;
use crate::image::Image;
use crate::ui::code::{self, Code};

/// A function whose entry is replaced: its code, and how many of its first bytes move to the
/// trampoline (whole instructions that work at any address).
pub struct Detour {
    pub code: Code,
    pub moved: usize,
}

impl Detour {
    /// The bytes that move: the pattern's first run, cut to `moved`.
    pub fn moved_bytes(&self) -> Vec<u8> {
        code::runs(self.code.bytes)
            .first()
            .filter(|(offset, run)| *offset == 0 && run.len() >= self.moved)
            .map(|(_, run)| run[..self.moved].to_vec())
            .unwrap_or_default()
    }
}

// --- The menu's widgets --------------------------------------------------------------------------

/// `(node, root, first)`: a built page's widgets are attached to the screen.
pub const ATTACH: Detour = Detour {
    code: Code {
        name: "a page's widgets attached",
        rva: 0x57E_5AB0,
        bytes: "41 57 41 56 56 57 53 48 83 EC 50 80 B9 7E 01 00 00 00",
    },
    moved: 11,
};
/// `(widget, message)`: a message handed to a widget, the focus messages among them.
pub const SEND: Detour = Detour {
    code: Code {
        name: "a message sent to a widget",
        rva: 0x59_1110,
        bytes: "56 57 48 83 EC 28 48 8B 01 48 89 D6 48 89 CF",
    },
    moved: 6,
};
/// `(router, event) -> handled`: an input event on its way to the menu.
pub const ROUTE: Detour = Detour {
    code: Code {
        name: "the menu's input router",
        rva: 0x22B_EE30,
        bytes: "56 57 53 48 83 EC 30 48 89 CF 48 89 D6 8B 49 1C",
    },
    moved: 7,
};
/// `(widget)`: the base constructor of every widget that holds others.
pub const CONTAINER: Detour = Detour {
    code: Code {
        name: "the container widget's constructor",
        rva: 0x122_3420,
        bytes: "56 48 83 EC 20 48 89 CE E8 ?? ?? ?? ?? 48 8D 05",
    },
    moved: 5,
};

/// The classes of the messages and events, by their virtual tables.
pub const FOCUS_GAINED: u64 = 0x631_7300;
pub const FOCUS_LOST: u64 = 0x631_7340;
/// The router's event for the accept button.
pub const ACCEPT_EVENT: u64 = 0x631_8160;
/// The two text widgets.
pub const TEXT_CLASS: u64 = 0x61A_2C90;
pub const TEXT_DERIVED_CLASS: u64 = 0x61A_38E0;

// --- Screens and events --------------------------------------------------------------------------

/// `(manager, screen, source, arguments, flag)`: open a screen. On another thread than the
/// manager's it queues a message under the manager's lock (read).
pub const OPEN_SCREEN: Detour = Detour {
    code: Code {
        name: "opening a screen",
        rva: 0x230_98A0,
        bytes: "48 83 EC 38 8A 44 24 60 C6 44 24 28 01 88 44 24 20",
    },
    moved: 8,
};
/// Where the pointer to the screens' manager is kept.
pub const SCREEN_MANAGER: u64 = 0x999_ABD8;
/// The size of an open-screen call's arguments, and where the screen's own argument sits in them
/// (their constructor, +0x2309DB0, clears the rest).
pub const SCREEN_ARGUMENTS: usize = 0x20;
pub const SCREEN_ARGUMENT: usize = 0x18;
/// The argument the pause menu opens its pages with.
pub const FROM_PAUSE_MENU: u32 = 0xD174_B801;
/// `(queue, channel, record)`: an event put on a UI app's channel, where the script natives
/// read it.
pub const PUSH_EVENT: Detour = Detour {
    code: Code {
        name: "an event put on a UI channel",
        rva: 0x1DE_AA80,
        bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 58 01 00 00",
    },
    moved: 19,
};

// --- Settings: tabs ------------------------------------------------------------------------------

/// `(page)`: the Settings screen's tabs made.
pub const POPULATE_TABS: Detour = Detour {
    code: Code {
        name: "the Settings tabs made",
        rva: 0x23A_5590,
        bytes: "56 57 48 83 EC 58 48 89 CE 48 81 C1 D8 0E 00 00",
    },
    moved: 6,
};
/// `(page, &id, label, help, template)`: one tab added after the others.
pub const ADD_TAB: Detour = Detour {
    code: Code {
        name: "a Settings tab added",
        rva: 0x23A_5790,
        bytes: "41 57 41 56 41 54 56 57 55 53 48 83 EC 40 48 8B 81 D8 0E 00 00",
    },
    moved: 14,
};
/// The template of a plain Settings tab.
pub const TAB_TEMPLATE: u32 = 0xE4DF_46D5;
/// `(model, &tab)`: a tab's rows made. It gives the rows of the tab before back to their pool
/// first (read: each row's first virtual function).
pub const BUILD_TAB: Detour = Detour {
    code: Code {
        name: "a Settings tab's rows made",
        rva: 0x239_D470,
        bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC B8 01 00 00",
    },
    moved: 19,
};
/// `(model, &count) -> rows and headings`: the last step of [`BUILD_TAB`]'s fill, which sorts the
/// sections and counts their rows.
pub const COUNT_ROWS: Detour = Detour {
    code: Code {
        name: "a Settings tab's rows counted",
        rva: 0x239_E0A0,
        bytes: "41 56 56 57 53 48 83 EC 28 48 89 CF 48 8B 89 20 02 00 00",
    },
    moved: 9,
};

/// `(page)`: the tab that is open built and shown again.
pub const REFRESH_TAB: Code = Code {
    name: "the open Settings tab built again",
    rva: 0x239_D1B0,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 08 01 00 00 48 8B 81 D8 0E 00 00",
};
/// `(page, address)`: the player changed the setting whose value is at this address.
pub const VALUE_CHANGED: Detour = Detour {
    code: Code {
        name: "a setting changed by the player",
        rva: 0x23A_7A20,
        bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 38 07 00 00 48 8D 59 10 48 89 D7",
    },
    moved: 19,
};
/// Where the pointer to the Settings page is kept: set as the page is made (+0x23A5515), cleared
/// as it goes (+0x23A59F9).
pub const SETTINGS_PAGE: u64 = 0x78A_EF40;
/// In the page: the number of the tab that is open (-1: none), and the array of its tabs.
pub const PAGE_OPEN_TAB: u64 = 0x1B6C;
pub const PAGE_TAB_ARRAY: u64 = 0xEF8;
/// In the page: the number of the row the player is on, which the list writes
/// (`FocusedItemIndex`, by its hash at +0x239D14A; read by +0x239B480), and the open tab's rows
/// model.
pub const PAGE_FOCUSED_ROW: u64 = 0x1B70;
pub const PAGE_MODEL: u64 = 0x1008;
/// In a tab: its id.
pub const TAB_ID: u64 = 0x30;

/// In a tab's rows model: the sections' count and array, and the tab's id.
pub const MODEL_SECTIONS: u64 = 0x21C;
pub const MODEL_SECTION_ARRAY: u64 = 0x220;
pub const MODEL_TAB: u64 = 0x22C;
/// A section: its size, the room for rows in it, its rows' count and array, and its heading's text hash. Sections are
/// shown by their order number, the highest first (read).
pub const SECTION_BYTES: u64 = 0x20;
pub const SECTION_ROOM: u64 = 0x00;
pub const SECTION_ROWS: u64 = 0x04;
pub const SECTION_ROW_ARRAY: u64 = 0x08;
pub const SECTION_HEADING: u64 = 0x10;
/// In a section, one byte: whether it has a row to show (set as its rows are counted, +0x23A0870).
pub const SECTION_SHOWN: u64 = 0x18;

// --- Settings: rows ------------------------------------------------------------------------------

/// `(model, &{heading, order}) -> section`: the section with that heading, or a new one.
pub const FIND_SECTION: Code = Code {
    name: "a Settings section found or made",
    rva: 0x239_E120,
    bytes: "56 57 53 48 83 EC 20 48 85 D2 74 0B 48 89 D0",
};
/// `(section, label, flag)`: a plain row from the pool, added to the section. With no row free it
/// runs into a breakpoint, which ends the game: `rows::Pool` is asked first.
pub const ADD_ROW: Code = Code {
    name: "a Settings row added",
    rva: 0x239_E610,
    bytes: "56 57 55 53 48 83 EC 28 48 89 CE 48 8B 0D ?? ?? ?? ?? 49 BA 00 00 00 00 FF FF FF FF",
};
/// `(row)`: the constructor of the game's brightness button, the plain button's look.
pub const BUTTON_ROW: Code = Code {
    name: "the Settings button row's constructor",
    rva: 0x239_F9C0,
    bytes: "56 48 83 EC 20 48 89 CE E8 33 00 00 00",
};
/// `(row, view)`: tells the screen whether a row is unlocked and can be chosen.
pub const SHOW_STATE: Code = Code {
    name: "a Settings row's state shown",
    rva: 0x239_F8F0,
    bytes: "56 57 48 83 EC 28 48 89 D6 48 89 CF",
};
/// `(row, &interface)`: the row's interfaces, no command among them.
pub const NO_COMMAND: Code = Code {
    name: "a Settings row's interfaces",
    rva: 0x239_EF20,
    bytes: "48 89 C8 8B 0A 81 F9 69 B9 24 05 74 0D 81 F9 7F E3 E5 58",
};
/// `(id)`: runs one of the five built-in Settings buttons, by the row's id. Whether the game
/// calls it as a row gets the focus or as it is pressed is not known yet.
pub const RUN_BUTTON: Detour = Detour {
    code: Code {
        name: "a built-in Settings button",
        rva: 0x263_C830,
        bytes: "81 F9 93 B2 21 0D 7E 21 81 F9 94 B2 21 0D",
    },
    moved: 6,
};

/// `(&reference) -> row`: a row of the kind its setting asks for, from the pool. Like [`ADD_ROW`]
/// it runs into a breakpoint when no row is free.
pub const MAKE_ROW: Code = Code {
    name: "a Settings row made from its setting",
    rva: 0x23A_1050,
    bytes: "56 57 53 48 83 EC 20 48 8B 01 48 89 CE 48 85 C0 74 09 48 8B 40 08 48 8B",
};
/// `(section, room)`: room for that many rows in a section.
pub const GROW_SECTION: Code = Code {
    name: "a Settings section's room",
    rva: 0x22B_E480,
    bytes: "41 56 56 57 53 48 83 EC 28 4C 8D 74 24 20 89 D3 89 D6 48 89",
};

/// Where the pointer to the rows' pool is kept.
pub const ROW_POOL: u64 = 0x752_77B8;
/// The virtual tables of the rows: the brightness button's (ten functions, then the next
/// table), the switch's and the four gauges' (whole numbers with and without a sign, decimals,
/// and one of several choices; read in what each does with its lowest and highest value).
pub const BUTTON_CLASS: u64 = 0x61C_64B0;
pub const SWITCH_CLASS: u64 = 0x61C_AE80;
pub const GAUGE_CLASSES: [u64; 4] = [0x61C_ACA0, 0x61C_AD60, 0x61C_AE20, 0x61C_B800];
/// The first virtual function of every row: it gives the row back to the pool.
const FREE_ROW: u64 = 0x239_F170;
/// A row's fields: its order in its section (the highest first; read), its label's and its help's
/// text hashes, its state (0 can be used, 1 locked, 2 hidden), whether it is greyed, and, in a
/// switch or a gauge, the reference to its value ([`REFERENCE_BYTES`]).
pub const ROW_ORDER: u64 = 0x18;
pub const ROW_LABEL: u64 = 0x1C;
pub const ROW_HELP: u64 = 0x20;
pub const ROW_STATE: u64 = 0x38;
pub const ROW_GREYED: u64 = 0x54;
/// The state of a row that is not shown, and not counted.
pub const HIDDEN_ROW: u8 = 2;
pub const ROW_REFERENCE: u64 = 0x40;
pub const REFERENCE_BYTES: usize = 0x18;
/// A switch's or a gauge's functions that read its setting again: its values, and whether it can
/// be used.
pub const READ_VALUES: u64 = 7;
pub const READ_STATE: u64 = 8;
/// A gauge's lowest and highest value and its step, four bytes each, once its values were read.
pub const GAUGE_LOWEST: u64 = 0x6C;
pub const GAUGE_HIGHEST: u64 = 0x70;
pub const GAUGE_STEP: u64 = 0x74;
/// In a reference: the address of the value.
pub const REFERENCE_VALUE: usize = 0x10;

// --- Texts ---------------------------------------------------------------------------------------

/// `(&table, hash, exact, &found) -> entry`: a text's entry by its hash, under the text lock.
pub const FIND_TEXT: Detour = Detour {
    code: crate::ui::FIND_ENTRY,
    moved: 16,
};
/// The text table's lock, which every caller of [`FIND_TEXT`] holds (its caller's, at +0xC3F5D9).
pub const TEXT_LOCK: u64 = 0xAB4_44B8;
/// The virtual table of a plain text entry, `{table, words}`: six functions, the second of which
/// is [`crate::ui::GET_WORDS`].
pub const PLAIN_TEXT_CLASS: u64 = 0x650_1A20;
const FREE_TEXT: u64 = 0x375_6740;
/// The handle the lookup takes, and answers, for "every table": the game counts no use of it.
pub const EVERY_TABLE: u64 = 0xFFFF_FFFE_A5B6_7FD4;

// --- The check -----------------------------------------------------------------------------------

/// A virtual table of the game: where it is, and what some of its functions must be.
struct Class {
    name: &'static str,
    rva: u64,
    slots: &'static [(u64, u64)],
}

/// The bytes of a virtual table's slot.
pub const SLOT: u64 = 8;

const CLASSES: [Class; 7] = [
    Class {
        name: "the button row",
        rva: BUTTON_CLASS,
        slots: &[(0, FREE_ROW), (1, NO_COMMAND.rva), (9, 0x239_FA90)],
    },
    Class {
        name: "the switch row",
        rva: SWITCH_CLASS,
        slots: &[(0, FREE_ROW), (7, 0x23A_39C0), (8, 0x23A_36D0)],
    },
    Class {
        name: "a gauge row (1)",
        rva: GAUGE_CLASSES[0],
        slots: &[(0, FREE_ROW), (7, 0x23A_4B80), (8, 0x23A_36D0)],
    },
    Class {
        name: "a gauge row (2)",
        rva: GAUGE_CLASSES[1],
        slots: &[(0, FREE_ROW), (7, 0x23A_4410), (8, 0x23A_36D0)],
    },
    Class {
        name: "a gauge row (3)",
        rva: GAUGE_CLASSES[2],
        slots: &[(0, FREE_ROW), (7, 0x23A_3CF0), (8, 0x23A_36D0)],
    },
    Class {
        name: "a gauge row (4)",
        rva: GAUGE_CLASSES[3],
        slots: &[(0, FREE_ROW), (7, 0x23A_3550), (8, 0x23A_36D0)],
    },
    Class {
        name: "a plain text",
        rva: PLAIN_TEXT_CLASS,
        slots: &[(0, FREE_TEXT), (1, crate::ui::GET_WORDS.rva)],
    },
];

/// The functions replaced.
const DETOURS: [&Detour; 13] = [
    &ATTACH,
    &SEND,
    &ROUTE,
    &CONTAINER,
    &OPEN_SCREEN,
    &PUSH_EVENT,
    &POPULATE_TABS,
    &ADD_TAB,
    &BUILD_TAB,
    &COUNT_ROWS,
    &RUN_BUTTON,
    &FIND_TEXT,
    &VALUE_CHANGED,
];
/// The functions only called.
const CALLED: [&Code; 9] = [
    &FIND_SECTION,
    &ADD_ROW,
    &BUTTON_ROW,
    &SHOW_STATE,
    &NO_COMMAND,
    &REFRESH_TAB,
    &MAKE_ROW,
    &GROW_SECTION,
    &crate::ui::GET_WORDS,
];

/// Every function of this module.
fn functions() -> Vec<&'static Code> {
    DETOURS
        .iter()
        .map(|detour| &detour.code)
        .chain(CALLED)
        .collect()
}

/// Whether the virtual tables hold the functions they should, read through `memory` with the
/// image at `base`.
fn classes_hold(memory: &impl Memory, base: u64) -> bool {
    CLASSES.iter().all(|class| {
        let held = class.slots.iter().all(|(slot, function)| {
            memory.u64(base + class.rva + slot * SLOT) == Some(base + function)
        });
        if !held {
            tracing::warn!(
                "ui: the class of {} at +{:#X} is not as it should be; the pause menu is left alone",
                class.name,
                class.rva
            );
        }
        held
    })
}

/// Whether this game has the menu's functions and tables where they are expected. Checked once,
/// at the first call, which must come before any of them is hooked.
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| code::all_hold(image, &functions()) && classes_hold(image, image.at(0)))
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    #[test]
    fn every_function_has_a_pattern_inside_the_image_and_its_own_address() {
        let mut seen = std::collections::BTreeSet::new();
        for code in functions() {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
            assert!(
                code.rva + code::length(code.bytes) as u64 <= crate::image::MIN_IMAGE_SIZE,
                "{}",
                code.name
            );
            assert!(seen.insert(code.rva), "{} twice", code.name);
        }
    }

    #[test]
    fn every_detour_moves_enough_known_bytes_for_a_jump() {
        for detour in DETOURS {
            assert!(detour.moved >= 5, "{}", detour.code.name);
            assert_eq!(
                detour.moved_bytes().len(),
                detour.moved,
                "{}",
                detour.code.name
            );
        }
    }

    #[test]
    fn a_class_with_another_function_is_refused() {
        const BASE: u64 = 0x1_4000_0000;
        let mut memory = Made::default();
        for class in &CLASSES {
            for (slot, function) in class.slots {
                memory.put_u64(BASE + class.rva + slot * SLOT, BASE + function);
            }
        }
        assert!(classes_hold(&memory, BASE));
        memory.put_u64(BASE + SWITCH_CLASS, BASE + FREE_TEXT);
        assert!(!classes_hold(&memory, BASE));
    }

    /// Everything, checked against the image file of the supported build itself: set
    /// `ROMEVI_GAME_IMAGE` to its path (skipped without it, as in CI).
    #[test]
    fn every_function_and_class_is_in_the_image_file() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        struct File(Vec<u8>);
        impl Memory for File {
            fn bytes(&self, at: u64, out: &mut [u8]) -> bool {
                code::file_bytes(&self.0, at, out.len())
                    .map(|bytes| out.copy_from_slice(bytes))
                    .is_some()
            }
        }
        /// The address the image file asks to be loaded at, which its pointers are written for.
        const PREFERRED_BASE: u64 = 0x1_4000_0000;
        let file = File(std::fs::read(&path).expect("the image file"));
        for code in functions() {
            assert!(
                code::matches(code, |rva, out| file.bytes(rva, out)),
                "{} (+{:#X}) does not match",
                code.name,
                code.rva
            );
        }
        for class in &CLASSES {
            for (slot, function) in class.slots {
                assert_eq!(
                    file.u64(class.rva + slot * SLOT),
                    Some(PREFERRED_BASE + function),
                    "{}, slot {slot}",
                    class.name
                );
            }
        }
    }
}

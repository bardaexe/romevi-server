// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The keys as a run reads them: this frame's and the last frame's.

use super::*;
use std::collections::BTreeMap;

/// Windows' virtual keys of the modifiers: either Shift, Control or Alt (Menu)...
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
/// ...and each one's left and right key.
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;

/// The keys as in-game functions read them: what is held now, and the frame each key last went
/// down and up in. A run sees every press and release since its own last turn: one the budget
/// left out of a frame, or that waited, misses none.
#[derive(Default)]
pub(super) struct Keyboard {
    /// Frames so far.
    pub(super) frame: u64,
    pub(super) held: Vec<u32>,
    pub(super) pressed: BTreeMap<u32, u64>,
    pub(super) released: BTreeMap<u32, u64>,
    /// Edges after this frame count for the code running now: the run's last turn, or for
    /// other code (a message handler, a page callback) the frame before this one.
    pub(super) since: u64,
}

impl Keyboard {
    /// A new frame's keys.
    pub(super) fn next(&mut self, keys: Keys) {
        self.frame += 1;
        self.held = keys.held;
        for code in keys.pressed {
            self.pressed.insert(code, self.frame);
        }
        for code in keys.released {
            self.released.insert(code, self.frame);
        }
        self.since = self.frame - 1;
    }

    /// 0: held now; 1: pressed since [`Self::since`]; 2: released since then.
    pub(super) fn state(&self, which: u8, code: u32) -> bool {
        let edge = |edges: &BTreeMap<u32, u64>| {
            edges
                .iter()
                .any(|(got, at)| *at > self.since && same_key(code, *got))
        };
        match which {
            0 => self.held.iter().any(|got| same_key(code, *got)),
            1 => edge(&self.pressed),
            _ => edge(&self.released),
        }
    }
}

/// Generic and sided modifier keys stand for each other: the game may report either.
pub(super) fn same_key(wanted: u32, got: u32) -> bool {
    let generic = |code: u32| match code {
        VK_LSHIFT | VK_RSHIFT => VK_SHIFT,
        VK_LCONTROL | VK_RCONTROL => VK_CONTROL,
        VK_LMENU | VK_RMENU => VK_MENU,
        other => other,
    };
    wanted == got
        || (matches!(wanted, VK_SHIFT..=VK_MENU) && generic(got) == wanted)
        || (matches!(got, VK_SHIFT..=VK_MENU) && generic(wanted) == got)
}

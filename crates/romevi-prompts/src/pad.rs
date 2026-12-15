// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A game pad's controls, as the game's prompts picture them, and the virtual keys this crate
//! names.

/// Declares the controls and the list of all of them from one list.
macro_rules! pad_controls {
    ($($control:ident),* $(,)?) => {
        /// A control of a game pad.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum PadControl {
            $($control),*
        }

        impl PadControl {
            /// Every control, in the order declared.
            pub const ALL: &[Self] = &[$(Self::$control),*];
        }
    };
}

pad_controls!(
    Menu,
    View,
    A,
    B,
    X,
    Y,
    Up,
    Down,
    Left,
    Right,
    LeftShoulder,
    RightShoulder,
    LeftStick,
    RightStick,
    LeftTrigger,
    RightTrigger,
    LeftStickUp,
    LeftStickDown,
    LeftStickLeft,
    LeftStickRight,
    RightStickUp,
    RightStickDown,
    RightStickLeft,
    RightStickRight,
);

impl PadControl {
    /// Its place in [`PadControl::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        self as usize
    }
}

/// Windows virtual keys this crate names.
pub mod vk {
    pub const LMB: u8 = 0x01;
    pub const RMB: u8 = 0x02;
    pub const MMB: u8 = 0x04;
    pub const MOUSE4: u8 = 0x05;
    pub const MOUSE5: u8 = 0x06;
    pub const BACK: u8 = 0x08;
    pub const TAB: u8 = 0x09;
    /// The mouse wheel, as the runtimes' bindings name it (no Windows key has these codes).
    pub const WHEEL_UP: u8 = 0x0E;
    pub const WHEEL_DOWN: u8 = 0x0F;
    pub const RETURN: u8 = 0x0D;
    pub const SHIFT: u8 = 0x10;
    pub const CONTROL: u8 = 0x11;
    pub const ALT: u8 = 0x12;
    pub const ESCAPE: u8 = 0x1B;
    pub const SPACE: u8 = 0x20;
    pub const LEFT: u8 = 0x25;
    pub const UP: u8 = 0x26;
    pub const RIGHT: u8 = 0x27;
    pub const DOWN: u8 = 0x28;

    /// A mouse button or the wheel.
    #[must_use]
    pub fn is_mouse(vk: u8) -> bool {
        matches!(
            vk,
            LMB | RMB | MMB | MOUSE4 | MOUSE5 | WHEEL_UP | WHEEL_DOWN
        )
    }

    /// Shift or Ctrl, either side: the keys that lean a vehicle.
    #[must_use]
    pub fn is_lean(vk: u8) -> bool {
        matches!(vk, SHIFT | CONTROL | 0xA0..=0xA3)
    }

    /// The keys a menu answers to: Enter, Backspace, Esc, Tab and the arrows.
    #[must_use]
    pub fn is_menu_key(vk: u8) -> bool {
        matches!(vk, RETURN | BACK | ESCAPE | TAB | LEFT | UP | RIGHT | DOWN)
    }
}

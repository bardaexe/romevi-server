// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's keys as the engine's.

use servo::{Code, Key, Modifiers, NamedKey};

/// The modifiers a key goes to the engine with. AltGr is Control and Alt together to Windows;
/// what it types is text, and the engine takes no text from a key with a modifier held.
pub(super) fn typed_modifiers(held: Modifiers, text: Option<&str>) -> Modifiers {
    let alt_graph = Modifiers::CONTROL | Modifiers::ALT;
    if held.contains(alt_graph) && text.is_some_and(|text| !text.is_empty()) {
        held - alt_graph
    } else {
        held
    }
}

/// What the game's key is to a page: its name and where it is on the keyboard.
pub(super) fn key(virtual_key: u32, text: Option<&str>, held: Modifiers) -> (Key, Code) {
    let named = |key: NamedKey, code: Code| (Key::Named(key), code);
    match virtual_key {
        0x08 => named(NamedKey::Backspace, Code::Backspace),
        0x09 => named(NamedKey::Tab, Code::Tab),
        0x0d => named(NamedKey::Enter, Code::Enter),
        0x10 | 0xa0 => named(NamedKey::Shift, Code::ShiftLeft),
        0xa1 => named(NamedKey::Shift, Code::ShiftRight),
        0x11 | 0xa2 => named(NamedKey::Control, Code::ControlLeft),
        0xa3 => named(NamedKey::Control, Code::ControlRight),
        0x12 | 0xa4 => named(NamedKey::Alt, Code::AltLeft),
        0xa5 => named(NamedKey::Alt, Code::AltRight),
        0x1b => named(NamedKey::Escape, Code::Escape),
        0x21 => named(NamedKey::PageUp, Code::PageUp),
        0x22 => named(NamedKey::PageDown, Code::PageDown),
        0x23 => named(NamedKey::End, Code::End),
        0x24 => named(NamedKey::Home, Code::Home),
        0x25 => named(NamedKey::ArrowLeft, Code::ArrowLeft),
        0x26 => named(NamedKey::ArrowUp, Code::ArrowUp),
        0x27 => named(NamedKey::ArrowRight, Code::ArrowRight),
        0x28 => named(NamedKey::ArrowDown, Code::ArrowDown),
        0x2d => named(NamedKey::Insert, Code::Insert),
        0x2e => named(NamedKey::Delete, Code::Delete),
        0x70..=0x7b => {
            const KEYS: [(NamedKey, Code); 12] = [
                (NamedKey::F1, Code::F1),
                (NamedKey::F2, Code::F2),
                (NamedKey::F3, Code::F3),
                (NamedKey::F4, Code::F4),
                (NamedKey::F5, Code::F5),
                (NamedKey::F6, Code::F6),
                (NamedKey::F7, Code::F7),
                (NamedKey::F8, Code::F8),
                (NamedKey::F9, Code::F9),
                (NamedKey::F10, Code::F10),
                (NamedKey::F11, Code::F11),
                (NamedKey::F12, Code::F12),
            ];
            let (key, code) = KEYS[(virtual_key - 0x70) as usize];
            named(key, code)
        }
        _ => {
            let code = match virtual_key {
                0x20 => Code::Space,
                0x30..=0x39 => [
                    Code::Digit0,
                    Code::Digit1,
                    Code::Digit2,
                    Code::Digit3,
                    Code::Digit4,
                    Code::Digit5,
                    Code::Digit6,
                    Code::Digit7,
                    Code::Digit8,
                    Code::Digit9,
                ][(virtual_key - 0x30) as usize],
                0x41..=0x5a => [
                    Code::KeyA,
                    Code::KeyB,
                    Code::KeyC,
                    Code::KeyD,
                    Code::KeyE,
                    Code::KeyF,
                    Code::KeyG,
                    Code::KeyH,
                    Code::KeyI,
                    Code::KeyJ,
                    Code::KeyK,
                    Code::KeyL,
                    Code::KeyM,
                    Code::KeyN,
                    Code::KeyO,
                    Code::KeyP,
                    Code::KeyQ,
                    Code::KeyR,
                    Code::KeyS,
                    Code::KeyT,
                    Code::KeyU,
                    Code::KeyV,
                    Code::KeyW,
                    Code::KeyX,
                    Code::KeyY,
                    Code::KeyZ,
                ][(virtual_key - 0x41) as usize],
                _ => Code::Unidentified,
            };
            let key = match text {
                Some(text) if !text.is_empty() => Key::Character(text.into()),
                // Control with a letter types nothing: its name is the letter, so that copy, paste
                // and select all work, whatever the keyboard's layout.
                _ if held.contains(Modifiers::CONTROL) && (0x41..=0x5a).contains(&virtual_key) => {
                    Key::Character(
                        char::from_u32(virtual_key)
                            .unwrap_or_default()
                            .to_ascii_lowercase()
                            .to_string()
                            .into(),
                    )
                }
                _ if virtual_key == 0x20 => Key::Character(" ".into()),
                _ => Key::Named(NamedKey::Unidentified),
            };
            (key, code)
        }
    }
}

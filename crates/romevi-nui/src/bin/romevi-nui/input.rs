// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's mouse and keys as the engine's.

use romevi_nui::ipc::ToHost;
use romevi_nui::keys::{self, LETTER_A, LETTER_Z};
use servo::{
    Code, DevicePoint, InputEvent, Key, KeyState, KeyboardEvent, Location, Modifiers, MouseButton,
    MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, NamedKey, WebView,
    WheelDelta, WheelEvent, WheelMode,
};

/// The player's hands on a web view: where the pointer is, and the modifiers held.
pub(super) struct Hands {
    pointer: DevicePoint,
    modifiers: Modifiers,
}

impl Hands {
    pub(super) fn new() -> Self {
        Self {
            pointer: DevicePoint::new(0.0, 0.0),
            modifiers: Modifiers::empty(),
        }
    }

    /// One of the game's words of the mouse or the keys, for this web view.
    pub(super) fn take(&mut self, webview: &WebView, input: &ToHost) {
        match input {
            ToHost::MouseMove { x, y } => self.point(webview, *x, *y),
            ToHost::MouseLeave => self.leave(webview),
            ToHost::MouseButton { button, down } => self.button(webview, *button, *down),
            ToHost::Wheel { delta } => self.wheel(webview, *delta),
            ToHost::Key { key, down, text } => {
                self.key(webview, *key, (*down, false), text.as_deref());
            }
            _ => {}
        }
    }

    /// The pointer is at `x`, `y` of the picture.
    pub(super) fn point(&mut self, webview: &WebView, x: f32, y: f32) {
        self.pointer = DevicePoint::new(x, y);
        webview.notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
            self.pointer.into(),
        )));
    }

    /// The pointer left the picture.
    pub(super) fn leave(&self, webview: &WebView) {
        webview.notify_input_event(InputEvent::MouseLeftViewport(
            MouseLeftViewportEvent::default(),
        ));
    }

    /// A mouse button (0 left, 1 middle, 2 right) went down or up.
    pub(super) fn button(&self, webview: &WebView, button: u8, down: bool) {
        let button = match button {
            0 => MouseButton::Primary,
            1 => MouseButton::Auxiliary,
            _ => MouseButton::Secondary,
        };
        let action = if down {
            MouseButtonAction::Down
        } else {
            MouseButtonAction::Up
        };
        webview.notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
            action,
            button,
            self.pointer.into(),
        )));
    }

    /// The wheel turned `delta` pixels.
    pub(super) fn wheel(&self, webview: &WebView, delta: f32) {
        let delta = WheelDelta {
            x: 0.0,
            y: f64::from(delta),
            z: 0.0,
            mode: WheelMode::DeltaPixel,
        };
        webview.notify_input_event(InputEvent::Wheel(WheelEvent::new(
            delta,
            self.pointer.into(),
            self.modifiers,
        )));
    }

    /// A key went down or up, or down again by itself (`repeat`); `text` is what it types.
    pub(super) fn key(
        &mut self,
        webview: &WebView,
        virtual_key: u32,
        (down, repeat): (bool, bool),
        text: Option<&str>,
    ) {
        let modifier = match virtual_key {
            0x10 | 0xa0 | 0xa1 => Modifiers::SHIFT,
            0x11 | 0xa2 | 0xa3 => Modifiers::CONTROL,
            0x12 | 0xa4 | 0xa5 => Modifiers::ALT,
            _ => Modifiers::empty(),
        };
        self.modifiers.set(modifier, down);
        let (key, code) = key(virtual_key, text, self.modifiers);
        let modifiers = typed_modifiers(self.modifiers, text);
        let state = if down { KeyState::Down } else { KeyState::Up };
        webview.notify_input_event(InputEvent::Keyboard(KeyboardEvent::new_without_event(
            state,
            key,
            code,
            Location::Standard,
            modifiers,
            repeat,
            false,
        )));
    }
}

/// The modifiers a key goes to the engine with. AltGr is Control and Alt together to Windows;
/// what it types is text, and the engine takes no text from a key with a modifier held.
pub(super) fn typed_modifiers(held: Modifiers, text: Option<&str>) -> Modifiers {
    let (control, alt) = (
        held.contains(Modifiers::CONTROL),
        held.contains(Modifiers::ALT),
    );
    if keys::typed_with_alt_graph(control, alt, text) {
        held - (Modifiers::CONTROL | Modifiers::ALT)
    } else {
        held
    }
}

/// F1 to F12, which follow each other.
const FUNCTION_KEYS: [(NamedKey, Code); 12] = [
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
            let (key, code) = FUNCTION_KEYS[(virtual_key - 0x70) as usize];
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
                LETTER_A..=LETTER_Z => [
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
                ][(virtual_key - LETTER_A) as usize],
                _ => Code::Unidentified,
            };
            let shortcut = keys::shortcut_letter(virtual_key, held.contains(Modifiers::CONTROL));
            let key = match (text, shortcut) {
                (Some(text), _) if !text.is_empty() => Key::Character(text.into()),
                (_, Some(letter)) => Key::Character(letter.to_string()),
                _ if virtual_key == 0x20 => Key::Character(" ".into()),
                _ => Key::Named(NamedKey::Unidentified),
            };
            (key, code)
        }
    }
}

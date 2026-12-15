// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The player's mouse and keyboard keys: `bindings.ini`, the file the launcher's controls page
//! writes and the runtime reads (`LARP_MNK_BINDINGS`), read with the launcher's own rules.
//!
//! The reading rules (`entry`, `keys`, `key_code`, `key_name`, the controls and their defaults)
//! are a copy of the launcher's `src-tauri/src/mnk_bindings.rs`, as the two repositories share
//! code by copy; `the_key_names_are_the_launchers` checks them against the launcher's file when
//! it is beside this repository.

use crate::pad::PadControl;

/// One control: its name in the file, older names the runtime also reads, its keys by default,
/// and whether it takes one key only.
pub struct Control {
    pub key: &'static str,
    pub aliases: &'static [&'static str],
    pub default: &'static [&'static str],
    pub single: bool,
}

const fn many(key: &'static str, default: &'static [&'static str]) -> Control {
    Control {
        key,
        aliases: &[],
        default,
        single: false,
    }
}

const fn one(
    key: &'static str,
    aliases: &'static [&'static str],
    default: &'static [&'static str],
) -> Control {
    Control {
        key,
        aliases,
        default,
        single: true,
    }
}

/// Every control the runtime reads, in its order (the launcher's `CONTROLS`).
pub const CONTROLS: &[Control] = &[
    many("MoveUp", &["W"]),
    many("MoveDown", &["S"]),
    many("MoveLeft", &["A"]),
    many("MoveRight", &["D"]),
    many("Sprint", &[]),
    many("RT", &["Mouse1"]),
    many("LT", &["Mouse2"]),
    many("A", &["Shift", "Enter"]),
    many("B", &["R", "Backspace"]),
    many("X", &["Space", "X"]),
    many("Y", &["F"]),
    many("LB", &["Tab"]),
    many("RB", &["Q", "Mouse5"]),
    many("LS", &["Ctrl"]),
    many("RS", &["C", "Mouse3"]),
    many("Focus", &["CapsLock", "Mouse4"]),
    many("Menu", &["Esc"]),
    many("View", &["V"]),
    many("DpadUp", &["Up"]),
    many("DpadDown", &["Down"]),
    many("DpadLeft", &["Left"]),
    many("DpadRight", &["E", "Right"]),
    one("Handbrake", &[], &["Space"]),
    one("AircraftYawLeft", &["aircraft_yaw_left", "YawLeft"], &["Q"]),
    one(
        "AircraftYawRight",
        &["aircraft_yaw_right", "YawRight"],
        &["E"],
    ),
    one("Headlights", &["headlights"], &["H"]),
    one("QuickThrow", &["quick_throw"], &["G"]),
    one("SwitchShoulder", &["switch_shoulder"], &["X"]),
    one("Dive", &["dive"], &["Ctrl"]),
    one("VehicleAim", &["vehicle_aim"], &["Mouse2"]),
    one("RightStickMouse", &["right_stick_mouse"], &["Alt"]),
    many("LookUp", &["I"]),
    many("LookDown", &["K"]),
    many("LookLeft", &["J"]),
    many("LookRight", &["L"]),
];

/// The pad control each control of the file presses.
const PRESSES: &[(&str, PadControl)] = {
    use PadControl as C;
    &[
        ("MoveUp", C::LeftStickUp),
        ("MoveDown", C::LeftStickDown),
        ("MoveLeft", C::LeftStickLeft),
        ("MoveRight", C::LeftStickRight),
        ("RT", C::RightTrigger),
        ("LT", C::LeftTrigger),
        ("A", C::A),
        ("B", C::B),
        ("X", C::X),
        ("Y", C::Y),
        ("LB", C::LeftShoulder),
        ("RB", C::RightShoulder),
        ("LS", C::LeftStick),
        ("RS", C::RightStick),
        ("Menu", C::Menu),
        ("View", C::View),
        ("DpadUp", C::Up),
        ("DpadDown", C::Down),
        ("DpadLeft", C::Left),
        ("DpadRight", C::Right),
        ("LookUp", C::RightStickUp),
        ("LookDown", C::RightStickDown),
        ("LookLeft", C::RightStickLeft),
        ("LookRight", C::RightStickRight),
    ]
};

/// The virtual key a key name stands for, as the runtime reads it (the launcher's `key_code`).
pub fn key_code(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16)
            .ok()
            .filter(|v| *v > 0 && *v < 255);
    }
    Some(match name.as_str() {
        "MOUSE1" | "LMB" | "LEFTMOUSE" => 1,
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => 2,
        "MOUSE3" | "MMB" => 4,
        "MOUSE4" | "XBUTTON1" => 5,
        "MOUSE5" | "XBUTTON2" => 6,
        "WHEELUP" => 0x0E,
        "WHEELDOWN" => 0x0F,
        "BACKSPACE" | "BACK" => 8,
        "TAB" => 9,
        "ENTER" | "RETURN" => 13,
        "SHIFT" => 16,
        "LSHIFT" | "LEFT_SHIFT" | "LEFTSHIFT" => 0xA0,
        "RSHIFT" | "RIGHT_SHIFT" | "RIGHTSHIFT" => 0xA1,
        "CTRL" | "CONTROL" => 17,
        "LCTRL" | "LCONTROL" | "LEFT_CTRL" | "LEFTCTRL" => 0xA2,
        "RCTRL" | "RCONTROL" | "RIGHT_CTRL" | "RIGHTCTRL" => 0xA3,
        "ALT" | "MENU" => 18,
        "LALT" | "LMENU" | "LEFT_ALT" | "LEFTALT" => 0xA4,
        "RALT" | "RMENU" | "RIGHT_ALT" | "RIGHTALT" => 0xA5,
        "CAPSLOCK" | "CAPS" => 0x14,
        "ESC" | "ESCAPE" => 27,
        "SPACE" | "SPACEBAR" => 32,
        "PAGEUP" | "PGUP" => 0x21,
        "PAGEDOWN" | "PGDN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" | "ARROW_LEFT" => 37,
        "UP" | "ARROW_UP" => 38,
        "RIGHT" | "ARROW_RIGHT" => 39,
        "DOWN" | "ARROW_DOWN" => 40,
        "INSERT" | "INS" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "NUM0" | "NUMPAD0" => 0x60,
        "NUM1" | "NUMPAD1" => 0x61,
        "NUM2" | "NUMPAD2" => 0x62,
        "NUM3" | "NUMPAD3" => 0x63,
        "NUM4" | "NUMPAD4" => 0x64,
        "NUM5" | "NUMPAD5" => 0x65,
        "NUM6" | "NUMPAD6" => 0x66,
        "NUM7" | "NUMPAD7" => 0x67,
        "NUM8" | "NUMPAD8" => 0x68,
        "NUM9" | "NUMPAD9" => 0x69,
        "F1" => 0x70,
        "F2" => 0x71,
        "F3" => 0x72,
        "F4" => 0x73,
        "F5" => 0x74,
        "F6" => 0x75,
        "F7" => 0x76,
        "F8" => 0x77,
        "F9" => 0x78,
        "F10" => 0x79,
        "F11" => 0x7A,
        "F12" => 0x7B,
        "SEMICOLON" => 0xBA,
        "EQUALS" | "PLUS" => 0xBB,
        "COMMA" => 0xBC,
        "MINUS" => 0xBD,
        "PERIOD" | "DOT" => 0xBE,
        "SLASH" => 0xBF,
        "GRAVE" | "TILDE" => 0xC0,
        "LBRACKET" => 0xDB,
        "BACKSLASH" => 0xDC,
        "RBRACKET" => 0xDD,
        "QUOTE" | "APOSTROPHE" => 0xDE,
        _ => return None,
    })
}

/// A virtual key's name as the runtime writes it (the launcher's `key_name`).
pub fn key_name(vk: u8) -> String {
    if vk.is_ascii_uppercase() || vk.is_ascii_digit() {
        return (vk as char).to_string();
    }
    match vk {
        1 => "Mouse1",
        2 => "Mouse2",
        4 => "Mouse3",
        5 => "Mouse4",
        6 => "Mouse5",
        0x0E => "WheelUp",
        0x0F => "WheelDown",
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        16 => "Shift",
        0xA0 => "LShift",
        0xA1 => "RShift",
        17 => "Ctrl",
        0xA2 => "LCtrl",
        0xA3 => "RCtrl",
        18 => "Alt",
        0xA4 => "LAlt",
        0xA5 => "RAlt",
        0x14 => "CapsLock",
        27 => "Esc",
        32 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        37 => "Left",
        38 => "Up",
        39 => "Right",
        40 => "Down",
        0x2D => "Insert",
        0x2E => "Delete",
        0x60..=0x69 => return format!("Num{}", vk - 0x60),
        0x70..=0x7B => return format!("F{}", vk - 0x6F),
        0xBA => "Semicolon",
        0xBB => "Equals",
        0xBC => "Comma",
        0xBD => "Minus",
        0xBE => "Period",
        0xBF => "Slash",
        0xC0 => "Grave",
        0xDB => "LBracket",
        0xDC => "Backslash",
        0xDD => "RBracket",
        0xDE => "Quote",
        _ => return format!("0x{vk:02X}"),
    }
    .to_owned()
}

/// A value that means no key, as the runtime reads it.
fn unbound(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "" | "none" | "unbound" | "off"
    )
}

/// A line's name and value, as the runtime reads them: the part before `#`, split at `=`.
fn entry(line: &str) -> Option<(&str, &str)> {
    let code = line.trim_start_matches('\u{FEFF}');
    let code = code.split('#').next().unwrap_or("").trim();
    if code.is_empty() || (code.starts_with('[') && code.ends_with(']')) {
        return None;
    }
    let (name, value) = code.split_once('=')?;
    Some((name.trim(), value.trim()))
}

/// Whether a name in the file is `key` or one of its older names.
fn names(name: &str, key: &str, aliases: &[&str]) -> bool {
    name.eq_ignore_ascii_case(key) || aliases.iter().any(|a| name.eq_ignore_ascii_case(a))
}

/// The values of every line of `key` (or an older name), in the file's order.
fn values<'a>(text: &'a str, key: &str, aliases: &[&str]) -> Vec<&'a str> {
    text.lines()
        .filter_map(entry)
        .filter(|(name, _)| names(name, key, aliases))
        .map(|(_, value)| value)
        .collect()
}

/// The keys of a control, as the runtime reads them (each line adds its keys, `none` adds
/// none); `None` when the file has no line for it.
pub fn keys(text: &str, control: &Control) -> Option<Vec<u8>> {
    let found = values(text, control.key, control.aliases);
    if found.is_empty() {
        return None;
    }
    let mut keys = Vec::new();
    for value in found {
        if unbound(value) {
            if control.single {
                keys.clear();
            }
            continue;
        }
        if control.single {
            keys = key_code(value).into_iter().collect();
        } else {
            keys.extend(value.split(',').filter_map(key_code));
        }
    }
    let mut seen = Vec::new();
    keys.retain(|k| {
        let new = !seen.contains(k);
        seen.push(*k);
        new
    });
    Some(keys)
}

/// A switch as the runtime reads it.
fn flag(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// How the sprint key works (`SprintMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SprintMode {
    /// Tapped: it presses A, so it is shown for A first.
    #[default]
    Tap,
    /// Held: it holds A, shown for A first too.
    HoldA,
    Click,
    Hold,
}

/// What the prompts show (`Prompts`, the launcher's "Button prompts").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// The device used last.
    #[default]
    Auto,
    Keys,
    Xbox,
    PlayStation,
}

impl Shown {
    /// The value as the file or `LARP_PROMPTS` spells it; `None` for anything else.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "keys" | "keycaps" | "keyboard" | "kb" => Self::Keys,
            "xbox" | "0" | "off" | "none" => Self::Xbox,
            "playstation" | "ps" | "dualsense" => Self::PlayStation,
            _ => return None,
        })
    }
}

/// The file, as the prompts need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings {
    /// Each pad control's keys, first choice first, by [`PadControl::index`].
    pub controls: Vec<Vec<u8>>,
    pub sprint: Vec<u8>,
    pub sprint_mode: SprintMode,
    /// 0 for none.
    pub handbrake: u8,
    pub yaw_left: u8,
    pub yaw_right: u8,
    pub keyboard_driving: bool,
    /// `None` when the file has no `Prompts` line (or one this does not read).
    pub shown: Option<Shown>,
}

impl Bindings {
    /// The keys of `control`.
    #[must_use]
    pub fn keys(&self, control: PadControl) -> &[u8] {
        self.controls
            .get(control.index())
            .map_or(&[], Vec::as_slice)
    }

    /// The file `text`, each control without a line taking its default.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let read = |control: &Control| {
            keys(text, control).unwrap_or_else(|| {
                control
                    .default
                    .iter()
                    .filter_map(|name| key_code(name))
                    .collect()
            })
        };
        let named = |key: &str| CONTROLS.iter().find(|control| control.key == key);
        let of = |key: &str| named(key).map(read).unwrap_or_default();
        let single = |key: &str| of(key).first().copied().unwrap_or(0);
        let mut controls = vec![Vec::new(); PadControl::ALL.len()];
        for &(key, pressed) in PRESSES {
            controls[pressed.index()] = of(key);
        }
        let last = |key: &str| values(text, key, &[]).last().copied();
        let sprint_mode = match last("SprintMode").map(str::to_ascii_lowercase).as_deref() {
            Some("holda") => SprintMode::HoldA,
            Some("click") => SprintMode::Click,
            Some("hold" | "holdls") => SprintMode::Hold,
            _ => SprintMode::Tap,
        };
        let keyboard_driving = values(text, "KeyboardDriving", &["keyboard_driving"])
            .last()
            .and_then(|value| flag(value))
            .unwrap_or(true);
        Self {
            controls,
            sprint: of("Sprint"),
            sprint_mode,
            handbrake: single("Handbrake"),
            yaw_left: single("AircraftYawLeft"),
            yaw_right: single("AircraftYawRight"),
            keyboard_driving,
            shown: last("Prompts").and_then(Shown::parse),
        }
    }
}

/// The file the launcher writes as its defaults (its `DEFAULT_TEXT`).
pub const DEFAULT_TEXT: &str = "\
# Mouse and keyboard keys. Change them in the ROME VI launcher: the build's Game settings, Controls.
# Live hotkeys: F5 = on-foot mode, F6 = cursor lock, F8 = auto-center, [/] = AimSensitivity
Sensitivity = 0.135
NativeAim = 1
AimSensitivity = 0.0015
InvertY = 0
MenuMouse = 1
Prompts = auto
KeyboardDriving = 1
VehicleAutoCenter = auto
NativeActions = 1
WheelWeaponSwitch = 1
Headlights = H
QuickThrow = G
SwitchShoulder = X
Dive = Ctrl
VehicleAim = Mouse2
Handbrake = Space
AircraftYawLeft = Q
AircraftYawRight = E
Focus = CapsLock, Mouse4
RightStickMouse = Alt
MoveUp = W
MoveDown = S
MoveLeft = A
MoveRight = D
Sprint = none
SprintMode = tap
RT = Mouse1
LT = Mouse2
A = Shift, Enter
B = R, Backspace
X = Space, X
Y = F
LB = Tab
RB = Q, Mouse5
LS = Ctrl
RS = C, Mouse3
Menu = Esc
View = V
DpadUp = Up
DpadDown = Down
DpadLeft = Left
DpadRight = E, Right
LookUp = I
LookDown = K
LookLeft = J
LookRight = L
";

#[cfg(test)]
mod tests {
    use super::{Bindings, CONTROLS, DEFAULT_TEXT, Shown, SprintMode, key_code, key_name};
    use crate::pad::PadControl as C;

    #[test]
    fn the_default_file_gives_every_control_its_default_keys() {
        let b = Bindings::parse(DEFAULT_TEXT);
        let empty = Bindings::parse("");
        assert_eq!(empty.shown, None, "no Prompts line");
        assert_eq!(
            Bindings {
                shown: None,
                ..b.clone()
            },
            empty,
            "the defaults, line or not"
        );
        assert_eq!(b.keys(C::A), [0x10, 0x0D]);
        assert_eq!(b.keys(C::B), [b'R', 0x08]);
        assert_eq!(b.keys(C::X), [0x20, b'X']);
        assert_eq!(b.keys(C::RightShoulder), [b'Q', 6]);
        assert_eq!(b.keys(C::RightTrigger), [1]);
        assert_eq!(b.keys(C::LeftStickUp), [b'W']);
        assert_eq!(b.keys(C::RightStickUp), [b'I']);
        assert_eq!(b.keys(C::Right), [b'E', 0x27]);
        assert_eq!((b.handbrake, b.yaw_left, b.yaw_right), (0x20, b'Q', b'E'));
        assert!(b.sprint.is_empty());
        assert_eq!(b.sprint_mode, SprintMode::Tap);
        assert!(b.keyboard_driving);
        assert_eq!(b.shown, Some(Shown::Auto));
    }

    #[test]
    fn comments_older_names_none_and_repeated_lines_read_as_the_runtime_reads_them() {
        let text = "\u{FEFF}[keys]\n\
            A = Space # jump\n\
            A = Mouse4, nothing, 0x62\n\
            B = none\n\
            yawleft = Semicolon\n\
            aircraft_yaw_right = none\n\
            Handbrake = H\n\
            Handbrake = none\n\
            keyboard_driving = 0\n\
            Prompts = PS\n\
            SprintMode = HoldA\n\
            Sprint = LShift\n";
        let b = Bindings::parse(text);
        assert_eq!(b.keys(C::A), [0x20, 5, 0x62]);
        assert!(b.keys(C::B).is_empty());
        assert_eq!((b.handbrake, b.yaw_left, b.yaw_right), (0, 0xBA, 0));
        assert!(!b.keyboard_driving);
        assert_eq!(b.shown, Some(Shown::PlayStation));
        assert_eq!(
            (b.sprint.as_slice(), b.sprint_mode),
            (&[0xA0][..], SprintMode::HoldA)
        );
        assert_eq!(b.keys(C::X), [0x20, b'X'], "no line: the default");
    }

    #[test]
    fn every_key_name_reads_back_as_its_key() {
        for vk in 1..=254u8 {
            if let Some(read) = key_code(&key_name(vk)) {
                assert_eq!(read, vk, "{}", key_name(vk));
            }
        }
        for control in CONTROLS {
            for name in control.default {
                assert!(key_code(name).is_some(), "{name}");
            }
        }
    }

    /// The launcher's file, when it is beside this repository: its key tables and defaults
    /// must be the ones copied here. Elsewhere (CI) there is nothing to compare.
    #[test]
    fn the_key_names_are_the_launchers() {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let Some(launcher) = here.ancestors().find_map(|dir| {
            let file = dir
                .join("romevi-client")
                .join("src-tauri")
                .join("src")
                .join("mnk_bindings.rs");
            file.is_file().then_some(file)
        }) else {
            return;
        };
        let theirs = std::fs::read_to_string(launcher)
            .unwrap()
            .replace("\r\n", "\n");
        let ours = include_str!("bindings.rs").replace("\r\n", "\n");
        let body = |text: &str, start: &str, end: &str| {
            let from = text.find(start).unwrap_or_else(|| panic!("{start}"));
            let rest = &text[from..];
            let to = rest.find(end).map_or(rest.len(), |to| to + end.len());
            rest[..to].to_owned()
        };
        for (start, end) in [
            ("fn key_code(", "\n}\n"),
            ("fn key_name(", "\n}\n"),
            ("fn unbound(", "\n}\n"),
            ("fn entry(", "\n}\n"),
            ("const DEFAULT_TEXT", "\n\";\n"),
        ] {
            assert_eq!(
                body(&ours, start, end),
                body(&theirs, start, end),
                "{start}"
            );
        }
    }
}

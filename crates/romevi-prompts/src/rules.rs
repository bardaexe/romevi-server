// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which key a prompt shows for a pad control: the situation the player is in, the player's
//! keys, and how the runtime moves keys between pad buttons in vehicles.
//!
//! | Situation | Key shown for a pad control |
//! | --- | --- |
//! | Menu, Map | its keys without the mouse (the runtime gives the mouse to the menu); a menu key (Enter, Backspace, Esc, Tab, the arrows) first when one is bound |
//! | Foot, Passenger | its keys in the file's order; for A the sprint key first when it presses A |
//! | Driver, Boat, Pilot | what the runtime presses that control with there ([`fork`], [`stock`]) |
//! | any | a control left with no key: the pad's picture |
//!
//! The vehicle rows follow the runtime, so they are per runtime: [`fork`] mirrors the runtime
//! ROME VI ships (`eval_pad`), [`stock`] VODKA v0.7.x (`driving_keys_of`). In doubt, the Foot
//! row: what the prompts showed before, never worse.

use crate::bindings::{Bindings, SprintMode};
use crate::labels::{self, Cap};
use crate::pad::{PadControl, vk};

pub mod fork;
pub mod stock;

/// Where the player is, for the prompts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Situation {
    Menu,
    Map,
    Foot,
    Driver,
    Boat,
    Pilot,
    Passenger,
}

impl Situation {
    pub const ALL: [Self; 7] = [
        Self::Menu,
        Self::Map,
        Self::Foot,
        Self::Driver,
        Self::Boat,
        Self::Pilot,
        Self::Passenger,
    ];

    #[must_use]
    pub fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Foot)
    }
}

/// Whose vehicle remaps the keys follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    /// The runtime ROME VI ships, which attaches the framework.
    Fork,
    /// An unmodified runtime, with the framework self-hosted.
    Stock,
}

/// The keys `control` is pressed with in `situation`, best first.
#[must_use]
pub fn keys(runtime: Runtime, b: &Bindings, situation: Situation, control: PadControl) -> Vec<u8> {
    match situation {
        Situation::Menu | Situation::Map => menu(b, control),
        Situation::Foot | Situation::Passenger => foot(b, control),
        Situation::Driver | Situation::Boat | Situation::Pilot if !b.keyboard_driving => {
            foot(b, control)
        }
        Situation::Driver | Situation::Boat | Situation::Pilot => match runtime {
            Runtime::Fork => fork::vehicle(b, situation, control),
            Runtime::Stock => stock::vehicle(b, situation, control),
        },
    }
}

/// On foot: the control's keys; for A the sprint key first when it presses A.
#[must_use]
pub fn foot(b: &Bindings, control: PadControl) -> Vec<u8> {
    let mut keys = Vec::new();
    if control == PadControl::A && matches!(b.sprint_mode, SprintMode::Tap | SprintMode::HoldA) {
        keys.extend(&b.sprint);
    }
    keys.extend(b.keys(control));
    dedup(keys)
}

/// In a menu or on the map: the control's keys without the mouse, a menu key first.
#[must_use]
pub fn menu(b: &Bindings, control: PadControl) -> Vec<u8> {
    let keys: Vec<u8> = b
        .keys(control)
        .iter()
        .copied()
        .filter(|&key| !vk::is_mouse(key))
        .collect();
    let (menu, other): (Vec<u8>, Vec<u8>) = keys.into_iter().partition(|&key| vk::is_menu_key(key));
    dedup(menu.into_iter().chain(other).collect())
}

/// `keys` without repeats and without 0.
#[must_use]
pub fn dedup(keys: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(keys.len());
    for key in keys {
        if key != 0 && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

/// The mouse look cap of a right stick direction.
#[must_use]
pub fn look_cap(control: PadControl) -> Option<Cap> {
    Some(match control {
        PadControl::RightStickUp => labels::LOOK_UP,
        PadControl::RightStickDown => labels::LOOK_DOWN,
        PadControl::RightStickLeft => labels::LOOK_LEFT,
        PadControl::RightStickRight => labels::LOOK_RIGHT,
        _ => return None,
    })
}

/// The cap a prompt of `control` shows in `situation`: the first of its keys that `has` a cap.
/// The right stick's directions show the mouse that moves the camera, as the runtime's
/// prompts do, except in menus, where the mouse is the menu's. `None`: the pad's picture.
#[must_use]
pub fn cap(
    runtime: Runtime,
    b: &Bindings,
    situation: Situation,
    control: PadControl,
    has: &dyn Fn(Cap) -> bool,
) -> Option<Cap> {
    let in_menu = matches!(situation, Situation::Menu | Situation::Map);
    if let Some(look) = look_cap(control)
        && !in_menu
    {
        return has(look).then_some(look);
    }
    let key = keys(runtime, b, situation, control)
        .into_iter()
        .map(labels::cap_of)
        .find(|&cap| has(cap));
    key.or_else(|| look_cap(control).filter(|&look| has(look)))
}

/// What an icon of several controls (a stick's or the direction pad's directions) reads, set
/// in one cap: each control's key on foot, the right stick's as the mouse. `None` when a
/// control has no key with a label.
#[must_use]
pub fn group_labels(
    b: &Bindings,
    controls: &[PadControl],
    label: &dyn Fn(Cap) -> Option<String>,
) -> Option<Vec<String>> {
    if controls.len() > 1 && controls.iter().all(|&control| look_cap(control).is_some()) {
        return label(labels::LOOK).map(|mouse| vec![mouse]);
    }
    controls
        .iter()
        .map(|&control| {
            foot(b, control)
                .into_iter()
                .find_map(|key| label(labels::cap_of(key)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Runtime, Situation, cap, group_labels, keys};
    use crate::bindings::{Bindings, DEFAULT_TEXT};
    use crate::labels::{self, LOOK, LOOK_UP, us_printed};
    use crate::pad::PadControl as C;

    fn any(_: u16) -> bool {
        true
    }

    fn shown(text: &str, situation: Situation, control: C) -> Option<u16> {
        cap(
            Runtime::Fork,
            &Bindings::parse(text),
            situation,
            control,
            &any,
        )
    }

    #[test]
    fn menus_show_the_menu_key_and_the_world_the_first_key() {
        use Situation::*;
        // The pause map: recentre, 2D view, add marker, set destination, close.
        assert_eq!(shown(DEFAULT_TEXT, Map, C::LeftStick), Some(0x11));
        assert_eq!(
            shown(DEFAULT_TEXT, Map, C::RightStick),
            Some(u16::from(b'C'))
        );
        assert_eq!(shown(DEFAULT_TEXT, Map, C::X), Some(0x20));
        assert_eq!(shown(DEFAULT_TEXT, Map, C::A), Some(0x0D));
        assert_eq!(shown(DEFAULT_TEXT, Menu, C::B), Some(0x08));
        // On foot, the line's first key.
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::A), Some(0x10));
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::B), Some(u16::from(b'R')));
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::X), Some(0x20));
        assert_eq!(shown(DEFAULT_TEXT, Passenger, C::X), Some(0x20));
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::RightTrigger), Some(0x01));
        // The camera is the mouse in the world.
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::RightStickUp), Some(LOOK_UP));
        assert_eq!(
            shown(DEFAULT_TEXT, Menu, C::RightStickUp),
            Some(u16::from(b'I'))
        );
    }

    #[test]
    fn a_control_with_only_a_mouse_key_or_none_shows_the_pad_in_menus() {
        use Situation::*;
        assert_eq!(shown(DEFAULT_TEXT, Menu, C::RightTrigger), None);
        assert_eq!(shown(DEFAULT_TEXT, Foot, C::RightTrigger), Some(0x01));
        let unbound = DEFAULT_TEXT.replace("B = R, Backspace\n", "B = none\n");
        assert_eq!(shown(&unbound, Foot, C::B), None);
        // A key without a cap is passed over; none left: the pad.
        let b = Bindings::parse(DEFAULT_TEXT);
        let no_shift = |cap: u16| cap != 0x10;
        assert_eq!(cap(Runtime::Fork, &b, Foot, C::A, &no_shift), Some(0x0D));
        let nothing = |_: u16| false;
        assert_eq!(cap(Runtime::Fork, &b, Foot, C::A, &nothing), None);
    }

    #[test]
    fn rebinds_are_followed() {
        use Situation::*;
        let moved = "A = Enter\nSprint = LShift\nSprintMode = tap\nHandbrake = H\n";
        assert_eq!(
            shown(moved, Foot, C::A),
            Some(0x10),
            "the sprint key, read as Shift"
        );
        assert_eq!(shown(moved, Menu, C::A), Some(0x0D));
        assert_eq!(shown(moved, Driver, C::A), Some(u16::from(b'H')));
        assert_eq!(shown(moved, Driver, C::X), Some(0x20), "Space is X's again");
        let click = "A = Enter\nSprint = LShift\nSprintMode = click\n";
        assert_eq!(shown(click, Foot, C::A), Some(0x0D));
        let numpad = "Y = Num5\nLB = Semicolon\n";
        assert_eq!(shown(numpad, Foot, C::Y), Some(0x65));
        assert_eq!(shown(numpad, Foot, C::LeftShoulder), Some(0xBA));
    }

    #[test]
    fn vehicles_show_what_the_runtime_presses_there() {
        use Situation::*;
        // A car: Space is the handbrake on A; W and S on the triggers; Shift and Ctrl lean.
        assert_eq!(shown(DEFAULT_TEXT, Driver, C::A), Some(0x20));
        assert_eq!(
            shown(DEFAULT_TEXT, Driver, C::RightTrigger),
            Some(u16::from(b'W'))
        );
        assert_eq!(
            shown(DEFAULT_TEXT, Driver, C::LeftTrigger),
            Some(u16::from(b'S'))
        );
        assert_eq!(shown(DEFAULT_TEXT, Driver, C::LeftStick), None);
        assert_eq!(shown(DEFAULT_TEXT, Driver, C::X), Some(u16::from(b'X')));
        assert_eq!(
            shown(DEFAULT_TEXT, Driver, C::RightShoulder),
            Some(u16::from(b'Q'))
        );
        // A boat: no handbrake, A keeps Enter (Shift leans).
        assert_eq!(shown(DEFAULT_TEXT, Boat, C::A), Some(0x0D));
        assert_eq!(shown(DEFAULT_TEXT, Boat, C::X), Some(0x20));
        // An aircraft: yaw on X and B, Space fires RB once Q yaws.
        assert_eq!(shown(DEFAULT_TEXT, Pilot, C::X), Some(u16::from(b'Q')));
        assert_eq!(shown(DEFAULT_TEXT, Pilot, C::B), Some(u16::from(b'E')));
        assert_eq!(shown(DEFAULT_TEXT, Pilot, C::RightShoulder), Some(0x20));
        assert_eq!(shown(DEFAULT_TEXT, Pilot, C::Right), Some(0x27));
        // Keyboard driving off: the on-foot keys everywhere.
        let off = "KeyboardDriving = 0\n";
        assert_eq!(shown(off, Driver, C::A), Some(0x10));
        assert_eq!(shown(off, Pilot, C::X), Some(0x20));
    }

    #[test]
    fn the_two_runtimes_agree_on_the_default_keys_in_a_car() {
        let b = Bindings::parse(DEFAULT_TEXT);
        for control in [C::A, C::LeftTrigger, C::RightTrigger, C::B] {
            let first = |runtime| {
                keys(runtime, &b, Situation::Driver, control)
                    .first()
                    .copied()
            };
            assert_eq!(first(Runtime::Fork), first(Runtime::Stock), "{control:?}");
        }
    }

    #[test]
    fn a_group_reads_each_controls_key_and_the_right_stick_as_the_mouse() {
        let b = Bindings::parse(DEFAULT_TEXT);
        let label = |cap| labels::label(cap, &us_printed);
        let left = [
            C::LeftStickUp,
            C::LeftStickLeft,
            C::LeftStickDown,
            C::LeftStickRight,
        ];
        assert_eq!(
            group_labels(&b, &left, &label),
            Some(vec!["W".into(), "A".into(), "S".into(), "D".into()])
        );
        let right = [C::RightStickUp, C::RightStickDown];
        assert_eq!(
            group_labels(&b, &right, &label),
            label(LOOK).map(|mouse| vec![mouse])
        );
        let pad = [C::Up, C::Down, C::Left, C::Right];
        assert_eq!(group_labels(&b, &pad, &label).map(|l| l.len()), Some(4));
        let unbound = Bindings::parse("DpadUp = none\n");
        assert_eq!(group_labels(&unbound, &pad, &label), None);
    }
}

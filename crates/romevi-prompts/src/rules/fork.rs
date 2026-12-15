// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The vehicle rows for the runtime ROME VI ships: what its `eval_pad`
//! (`crates/larp-hle/src/modules/gameinput/mnk.rs`) presses each pad control with, in a car, a
//! boat and an aircraft, with `KeyboardDriving = 1`.
//!
//! - Driving (car or boat): Shift and Ctrl lean, so they press no button; W / S press the
//!   triggers (the trigger keys stay, without the mouse button the trigger had); the left mouse
//!   button fires (RB).
//! - A car: the Handbrake key presses A, and nothing else.
//! - An aircraft: AircraftYawLeft presses X, AircraftYawRight B, and neither anything else;
//!   when one of them took RB's key, Space fires (RB) instead of pressing X.

use crate::bindings::Bindings;
use crate::pad::{PadControl, vk};
use crate::rules::{Situation, dedup, foot};

/// The pad buttons (every control but the triggers and the sticks' directions).
const BUTTONS: [PadControl; 14] = {
    use PadControl as C;
    [
        C::A,
        C::B,
        C::X,
        C::Y,
        C::LeftShoulder,
        C::RightShoulder,
        C::LeftStick,
        C::RightStick,
        C::Menu,
        C::View,
        C::Up,
        C::Down,
        C::Left,
        C::Right,
    ]
};

fn is_button(control: PadControl) -> bool {
    BUTTONS.contains(&control)
}

/// The keys `control` is pressed with in a vehicle the player drives or flies.
#[must_use]
pub fn vehicle(b: &Bindings, situation: Situation, control: PadControl) -> Vec<u8> {
    match situation {
        Situation::Driver | Situation::Boat => driving(b, situation == Situation::Driver, control),
        Situation::Pilot => piloting(b, control),
        _ => foot(b, control),
    }
}

fn driving(b: &Bindings, car: bool, control: PadControl) -> Vec<u8> {
    let handbrake = if car { b.handbrake } else { 0 };
    let kept = |keys: &[u8]| -> Vec<u8> {
        keys.iter()
            .copied()
            .filter(|&key| !vk::is_lean(key) && !(handbrake != 0 && key == handbrake))
            .collect()
    };
    let without = |control: PadControl, mouse: u8| -> Vec<u8> {
        b.keys(control)
            .iter()
            .copied()
            .filter(|&key| key != mouse)
            .collect()
    };
    let keys = match control {
        PadControl::A if handbrake != 0 => [vec![handbrake], kept(b.keys(control))].concat(),
        PadControl::RightTrigger => [
            without(control, vk::LMB),
            b.keys(PadControl::LeftStickUp).to_vec(),
        ]
        .concat(),
        PadControl::LeftTrigger => [
            without(control, vk::RMB),
            b.keys(PadControl::LeftStickDown).to_vec(),
        ]
        .concat(),
        PadControl::RightShoulder => [kept(b.keys(control)), vec![vk::LMB]].concat(),
        control if is_button(control) => kept(b.keys(control)),
        control => b.keys(control).to_vec(),
    };
    dedup(keys)
}

fn piloting(b: &Bindings, control: PadControl) -> Vec<u8> {
    let (left, right) = (b.yaw_left, b.yaw_right);
    let yaw = |key: u8| key != 0 && (key == left || key == right);
    let took_rb = b
        .keys(PadControl::RightShoulder)
        .iter()
        .any(|&key| yaw(key));
    let space_only_x = BUTTONS.iter().all(|&button| {
        let has = b.keys(button).contains(&vk::SPACE);
        if button == PadControl::X { has } else { !has }
    });
    let fallback = if took_rb && space_only_x && left != vk::SPACE && right != vk::SPACE {
        vk::SPACE
    } else {
        0
    };
    let kept = |keys: &[u8]| -> Vec<u8> {
        keys.iter()
            .copied()
            .filter(|&key| !yaw(key) && !(fallback != 0 && key == fallback))
            .collect()
    };
    let keys = match control {
        PadControl::X => [vec![left], kept(b.keys(control))].concat(),
        PadControl::B => [vec![right], kept(b.keys(control))].concat(),
        PadControl::RightShoulder => [vec![fallback], kept(b.keys(control))].concat(),
        PadControl::LeftTrigger | PadControl::RightTrigger => b
            .keys(control)
            .iter()
            .copied()
            .filter(|&key| !yaw(key))
            .collect(),
        control if is_button(control) => kept(b.keys(control)),
        control => b.keys(control).to_vec(),
    };
    dedup(keys)
}

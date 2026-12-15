// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The vehicle rows for an unmodified VODKA (v0.7.x): what its `driving_keys_of`
//! (`crates/larp-hle/src/modules/gameinput/mnk.rs`) puts on each pad control while driving. Its
//! aircraft keys are the ones [`super::fork`] has. Re-check this table against `mnk.rs` at every
//! VODKA update (`docs/design/KEY-PROMPTS.md`).
//!
//! VODKA's own extra lines (`Horn`, `AutoPadLayout`, the literal A key) are not the launcher's,
//! so the horn is the left stick's keys without the lean keys, and the on-foot layout is the
//! file's.

use crate::bindings::Bindings;
use crate::pad::{PadControl, vk};
use crate::rules::{Situation, dedup, foot};

/// The keys `control` is pressed with in a vehicle the player drives or flies.
#[must_use]
pub fn vehicle(b: &Bindings, situation: Situation, control: PadControl) -> Vec<u8> {
    let car = situation == Situation::Driver;
    let handbrake = if car { b.handbrake } else { 0 };
    let reserved = |key: u8| vk::is_lean(key) || (handbrake != 0 && key == handbrake);
    let literal = |control: PadControl| -> Vec<u8> {
        b.keys(control)
            .iter()
            .copied()
            .filter(|&key| !reserved(key) && !matches!(key, vk::WHEEL_UP | vk::WHEEL_DOWN))
            .collect()
    };
    let keys = match (situation, control) {
        (Situation::Pilot, _) => return super::fork::vehicle(b, situation, control),
        (Situation::Driver, PadControl::A) if handbrake != 0 => vec![handbrake],
        (_, PadControl::LeftStick) => b
            .keys(control)
            .iter()
            .copied()
            .filter(|&key| !vk::is_lean(key))
            .collect(),
        (_, PadControl::A | PadControl::X | PadControl::B) => literal(control),
        (_, PadControl::LeftTrigger) => b.keys(PadControl::LeftStickDown).to_vec(),
        (_, PadControl::RightTrigger) => b.keys(PadControl::LeftStickUp).to_vec(),
        (_, PadControl::RightShoulder) => b
            .keys(PadControl::RightTrigger)
            .iter()
            .copied()
            .filter(|&key| vk::is_mouse(key))
            .chain(b.keys(control).iter().copied())
            .filter(|&key| !reserved(key))
            .collect(),
        _ => return foot(b, control),
    };
    dedup(keys)
}

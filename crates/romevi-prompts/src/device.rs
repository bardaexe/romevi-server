// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which device the player used last, for the automatic look: a keyboard or mouse shows keys,
//! a PlayStation pad its symbols, any other pad the Xbox pictures.
//!
//! The host feeds what it sees: the keyboard and mouse from the framework's input poll, Xbox
//! pads through XInput, other pads as raw HID reports. Here: deciding from a report or a state
//! whether a pad is in use, so that a resting stick or a pad's steady reports do not count.

use crate::bindings::Shown;
use crate::choose::Look;

/// A device the player can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keys,
    Xbox,
    PlayStation,
}

impl Device {
    #[must_use]
    pub fn as_u8(self) -> u8 {
        match self {
            Self::Keys => 0,
            Self::Xbox => 1,
            Self::PlayStation => 2,
        }
    }

    #[must_use]
    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Xbox,
            2 => Self::PlayStation,
            _ => Self::Keys,
        }
    }
}

/// What the prompts show: the player's choice, or with Automatic the device used last.
#[must_use]
pub fn look(shown: Shown, last: Device) -> Look {
    match (shown, last) {
        (Shown::Keys, _) | (Shown::Auto, Device::Keys) => Look::Keys,
        (Shown::Xbox, _) | (Shown::Auto, Device::Xbox) => Look::Xbox,
        (Shown::PlayStation, _) | (Shown::Auto, Device::PlayStation) => Look::PlayStation,
    }
}

/// The device at the start, before anything is pressed: a pad when one is connected.
#[must_use]
pub fn at_start(pad: Option<Device>) -> Device {
    pad.unwrap_or(Device::Keys)
}

/// Sony's USB vendor id: its pads show the PlayStation symbols.
pub const SONY: u16 = 0x054C;
/// The DualSense pads (and the Edge); other Sony pads are read as a DualShock 4.
const DUALSENSE: [u16; 2] = [0x0CE6, 0x0DF2];
/// How far a stick (of 8 bits, resting at 128) moves before it counts.
const STICK_DEADZONE: u8 = 32;
/// How far a trigger (of 8 bits) is pulled before it counts.
const TRIGGER_DEADZONE: u8 = 30;
/// XInput's own deadzones: a stick of 16 bits, a trigger of 8.
const XINPUT_STICK_DEADZONE: i32 = 8000;

fn stick_moved(value: u8) -> bool {
    value.abs_diff(128) > STICK_DEADZONE
}

/// Whether a Sony pad's input report shows it in use: a stick out of its deadzone, a trigger
/// pulled, a button pressed. `None` for a report this does not read.
#[must_use]
pub fn sony_in_use(product: u16, report: &[u8]) -> Option<bool> {
    let id = *report.first()?;
    let at = |offset: usize| report.get(offset).copied();
    if DUALSENSE.contains(&product) {
        let base = match id {
            0x01 => 1,
            0x31 => 2,
            _ => return None,
        };
        let sticks = (0..4).map(|i| at(base + i)).collect::<Option<Vec<u8>>>()?;
        let triggers = [at(base + 4)?, at(base + 5)?];
        let buttons = [at(base + 7)?, at(base + 8)?, at(base + 9)? & 0x07];
        return Some(in_use(&sticks, triggers, buttons));
    }
    let base = match id {
        0x01 => 1,
        0x11 => 3,
        _ => return None,
    };
    let sticks = (0..4).map(|i| at(base + i)).collect::<Option<Vec<u8>>>()?;
    let buttons = [at(base + 4)?, at(base + 5)?, at(base + 6)? & 0x03];
    let triggers = [at(base + 7)?, at(base + 8)?];
    Some(in_use(&sticks, triggers, buttons))
}

/// The first button byte holds the direction pad (8: none) in its low four bits.
fn in_use(sticks: &[u8], triggers: [u8; 2], buttons: [u8; 3]) -> bool {
    sticks.iter().any(|&value| stick_moved(value))
        || triggers.iter().any(|&value| value > TRIGGER_DEADZONE)
        || buttons[0] & 0x0F != 8
        || buttons[0] & 0xF0 != 0
        || buttons[1] != 0
        || buttons[2] != 0
}

/// Whether an XInput pad's state shows it in use.
#[must_use]
pub fn xinput_in_use(buttons: u16, triggers: [u8; 2], sticks: [i16; 4]) -> bool {
    buttons != 0
        || triggers.iter().any(|&value| value > TRIGGER_DEADZONE)
        || sticks
            .iter()
            .any(|&value| i32::from(value).abs() > XINPUT_STICK_DEADZONE)
}

#[cfg(test)]
mod tests {
    use super::{Device, at_start, look, sony_in_use, xinput_in_use};
    use crate::bindings::Shown;
    use crate::choose::Look;

    /// A DualShock 4 USB report at rest: sticks centred, the direction pad neutral.
    fn ds4_rest() -> Vec<u8> {
        let mut report = vec![0u8; 64];
        report[0] = 0x01;
        report[1..5].fill(128);
        report[5] = 0x08;
        report[7] = 0xA4; // the report counter in the high bits
        report
    }

    #[test]
    fn a_dualshock_at_rest_is_not_in_use_and_a_press_or_a_push_is() {
        let rest = ds4_rest();
        assert_eq!(sony_in_use(0x09CC, &rest), Some(false));
        let mut cross = rest.clone();
        cross[5] |= 0x20;
        assert_eq!(sony_in_use(0x09CC, &cross), Some(true));
        let mut drift = rest.clone();
        drift[2] = 140;
        assert_eq!(sony_in_use(0x09CC, &drift), Some(false), "a little drift");
        drift[2] = 250;
        assert_eq!(sony_in_use(0x09CC, &drift), Some(true));
        let mut r2 = rest.clone();
        r2[9] = 200;
        assert_eq!(sony_in_use(0x09CC, &r2), Some(true));
        // Over Bluetooth the same fields start two bytes later.
        let mut bt = vec![0u8; 78];
        bt[0] = 0x11;
        bt[3..7].fill(128);
        bt[7] = 0x08;
        assert_eq!(sony_in_use(0x09CC, &bt), Some(false));
        bt[7] = 0x02;
        assert_eq!(sony_in_use(0x09CC, &bt), Some(true), "the direction pad");
        assert_eq!(sony_in_use(0x09CC, &[0x05, 1, 2]), None);
    }

    #[test]
    fn a_dualsense_reads_its_own_layout() {
        let mut usb = vec![0u8; 64];
        usb[0] = 0x01;
        usb[1..5].fill(128);
        usb[7] = 0x37; // the counter, where a DualShock has its trigger
        usb[8] = 0x08;
        assert_eq!(sony_in_use(0x0CE6, &usb), Some(false));
        usb[10] = 0x01; // the PS button
        assert_eq!(sony_in_use(0x0CE6, &usb), Some(true));
        let mut bt = vec![0u8; 78];
        bt[0] = 0x31;
        bt[2..6].fill(128);
        bt[9] = 0x08;
        assert_eq!(sony_in_use(0x0DF2, &bt), Some(false));
        bt[6] = 255;
        assert_eq!(sony_in_use(0x0DF2, &bt), Some(true), "L2");
    }

    #[test]
    fn an_xinput_pad_counts_past_its_deadzones() {
        assert!(!xinput_in_use(0, [0, 10], [1000, -7000, 0, 0]));
        assert!(xinput_in_use(0x1000, [0, 0], [0; 4]));
        assert!(xinput_in_use(0, [0, 31], [0; 4]));
        assert!(xinput_in_use(0, [0, 0], [0, 0, -9000, 0]));
    }

    #[test]
    fn automatic_follows_the_device_and_a_choice_holds() {
        assert_eq!(look(Shown::Auto, Device::Keys), Look::Keys);
        assert_eq!(look(Shown::Auto, Device::PlayStation), Look::PlayStation);
        assert_eq!(look(Shown::Keys, Device::Xbox), Look::Keys);
        assert_eq!(look(Shown::Xbox, Device::PlayStation), Look::Xbox);
        assert_eq!(at_start(None), Device::Keys);
        assert_eq!(at_start(Some(Device::Xbox)), Device::Xbox);
        for device in [Device::Keys, Device::Xbox, Device::PlayStation] {
            assert_eq!(Device::from_u8(device.as_u8()), device);
        }
    }
}

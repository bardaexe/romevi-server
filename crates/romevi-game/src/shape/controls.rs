// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit b442f07e (its pull
// request 1483): `mods/sixm/src/ped_shape.rs` (`Name`, `NAMES`, `never`, `add`, the
// limits, `control_for`, `size_for`) and their tests. FasterMP's file says of it: ported from
// VI:MP's `client/bodyshape.h`, `pedbody.h` and `bodynames.h` (GPL-3.0-or-later), which adapt the
// Modmee Character Editor (https://github.com/Modmee/modmee-character-editor, GPL-3.0-or-later,
// `source/src/plugin.cpp` and `creator.inc`); what each control does was worked out by SixNG
// (holdmysocks, GPL-3.0); the names and their more/less pairs follow Kerosene's Body Shape
// (`src/bodyshape.cpp`, by ACDevkit and the Kerosene contributors, MIT). Credit KLVS and Z-ROX.
// Changed by the ROME VI contributors, 2026: split from the game's memory and the holding
// (`game.rs`, `hold.rs`); the limits named.

//! The body controls a shape names: each name's "more" and "less" control in the game, the ones
//! never offered, and the limits a control's value and a body's size stay in.

use std::collections::BTreeMap;

/// The result of a control stays in here (Modmee's limits), unless the ped's own value is
/// outside already.
pub(crate) const CONTROL: (f32, f32) = (-0.5, 1.5);
/// The largest offset on a control: from one end of [`CONTROL`] to the other.
pub(crate) const MAX_OFFSET: f32 = CONTROL.1 - CONTROL.0;
/// A reading beyond this is no body control's value: not touched.
pub(crate) const MAX_OWN: f32 = 16.0;
/// The size a body stays in, as a factor of its model's full size. 0.942 is the smallest the
/// game makes a lead character; the game keeps the hips at one height whatever the size, so a
/// much bigger body walks on bent knees.
pub(crate) const SIZE: (f32, f32) = (0.942, 1.15);
/// The most controls one ped holds.
pub const MAX_CONTROLS: usize = 256;
/// The most hex digits a control's id has.
const MAX_ID_DIGITS: usize = 8;
/// The prefix a control's id may have.
const HEX_PREFIX: &str = "0x";
/// How close two values are to count as the same.
pub(crate) const SAME: f32 = 1e-4;

/// A name for one control, or for the two the game keeps on either side of a
/// ped's own value. `less` 0: one control, which a negative value lowers.
pub(crate) struct Name {
    pub(crate) key: &'static str,
    pub(crate) more: u32,
    pub(crate) less: u32,
}

const fn name(key: &'static str, more: u32, less: u32) -> Name {
    Name { key, more, less }
}

/// Every named control: its name, and its "more" and "less" control in the game.
pub(crate) const NAMES: &[Name] = &[
    name("chest_fat", 0xFBC1_8785, 0x4716_4EB7),
    name("chest_muscle", 0xF8CA_1901, 0),
    name("breast_size", 0x377B_0101, 0x48F9_0678),
    name("chest_height", 0xA064_C82B, 0x9B89_A2B0),
    name("belly_fat", 0xEFC8_58C0, 0x74A5_940E),
    name("belly_muscle", 0x860A_629A, 0),
    name("belly_round", 0xA1AE_DE2A, 0),
    name("love_handles", 0xB0C8_1E7F, 0x9FFE_C641),
    name("love_handles_muscle", 0x3F08_8CD7, 0),
    name("hip_fat", 0x0978_BF99, 0x596B_89F1),
    name("hip_muscle", 0xFC1A_AED3, 0),
    name("hip_width", 0x6C83_D62B, 0),
    name("hip_height", 0xA64A_2B22, 0xEE16_A69C),
    name("butt_fat", 0xB65F_7951, 0x1D70_BFC2),
    name("butt_muscle", 0x2267_FEEB, 0),
    name("butt_size", 0x5A50_2AE2, 0),
    name("thigh_fat", 0x525A_6395, 0x7636_CA63),
    name("thigh_muscle", 0x9E37_DC2E, 0),
    name("calf_fat", 0x4C92_B04A, 0xB392_5C52),
    name("calf_muscle", 0x798A_A11F, 0),
    name("shoulder_fat", 0x6D82_64CA, 0xFB03_9566),
    name("shoulder_muscle", 0xAB82_DA7B, 0),
    name("upper_arm_fat", 0xC8A4_1369, 0x5A70_29E5),
    name("upper_arm_muscle", 0x3765_7A6B, 0),
    name("biceps", 0xC0FD_5915, 0),
    name("triceps", 0xA981_E727, 0),
    name("forearm_fat", 0x7E5F_130B, 0x49C5_AC98),
    name("forearm_muscle", 0x33C4_E1EA, 0),
    name("back_fat", 0x722B_3991, 0xE794_22CF),
    name("back_muscle", 0x083E_8443, 0),
    name("neck_fat", 0x3346_33C1, 0xEFC4_DBFF),
    name("neck_muscle", 0x97D1_11CF, 0),
];

/// The controls never offered, as in Modmee: the head's size (three controls) and the game's age
/// control.
const NEVER: [u32; 4] = [0x9C97_8205, 0x5EBE_BBE7, 0x0B84_84E2, 0x976B_DCAB];

/// Whether control `id` is one never offered ([`NEVER`]).
pub(crate) fn never(id: u32) -> bool {
    NEVER.contains(&id)
}

/// Adds what `key = value` asks for: a name, or a control's id in 1 to 8 hex
/// digits. With two controls a positive value goes to "more" and a negative
/// one, as a positive offset, to "less".
pub fn add(out: &mut BTreeMap<u32, f32>, key: &str, value: f32) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("{key} is not a number"));
    }
    let value = value.clamp(-MAX_OFFSET, MAX_OFFSET);
    if let Some(n) = NAMES.iter().find(|n| n.key == key) {
        if n.less == 0 {
            out.insert(n.more, value);
        } else {
            out.insert(n.more, value.max(0.0));
            out.insert(n.less, (-value).max(0.0));
        }
    } else {
        let hex = key.strip_prefix(HEX_PREFIX).unwrap_or(key);
        let digits =
            (1..=MAX_ID_DIGITS).contains(&hex.len()) && hex.bytes().all(|b| b.is_ascii_hexdigit());
        let id = u32::from_str_radix(hex, 16)
            .ok()
            .filter(|id| digits && *id != 0)
            .ok_or_else(|| format!("{key} is no body control"))?;
        if never(id) {
            return Err(format!("{key} is not offered"));
        }
        out.insert(id, value);
    }
    if out.len() > MAX_CONTROLS {
        return Err("too many controls".to_owned());
    }
    Ok(())
}

pub(crate) fn same(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() <= by
}

/// A value a body control can have.
pub(crate) fn sane(value: f32) -> bool {
    value.is_finite() && value.abs() <= MAX_OWN
}

/// The ped's own value plus ours, within the limits.
pub(crate) fn control_for(own: f32, offset: f32) -> f32 {
    (own + offset).clamp(own.min(CONTROL.0), own.max(CONTROL.1))
}

/// The size of a ped whose own is `own` (1: the model's full size), at `scale` times it.
pub(crate) fn size_for(own: f32, scale: f32) -> f32 {
    (own * scale).clamp(own.min(SIZE.0), own.max(SIZE.1))
}

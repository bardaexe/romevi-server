// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives that read or break one window of a vehicle, held back from a vehicle whose model's
//! bone table is not loaded.
//!
//! `IS_VEHICLE_WINDOW_INTACT` (`0xC1FA4ED3F186EF59`, handler `+0x4A8ABD0`) looks the window's
//! bone up in the vehicle's model, and the game ends when a car exists while that table is not
//! there yet (seen right after a long teleport); `SMASH_VEHICLE_WINDOW` (`+0x4A95660`) and
//! `REMOVE_VEHICLE_WINDOW` (`+0x4A8D2D0`) find the same bone. Whether those two need the table
//! too, and where it is, still need confirming in the game (`romevi_game::entities::vehicle_bones`).
//!
//! Before such a call, the vehicle argument is looked up with the game's own lookup and its
//! model's table read: a vehicle whose table reads as missing refuses the call. A value that
//! names no vehicle, or a table that cannot be read, is left to the native.

use romevi_natives::{Call, Native};

use super::seat_checks::entity_value;

/// The natives held, and the parameter that takes the vehicle in each.
pub(super) const WINDOW_NATIVES: [(&str, usize); 3] = [
    ("IS_VEHICLE_WINDOW_INTACT", 0),
    ("SMASH_VEHICLE_WINDOW", 0),
    ("REMOVE_VEHICLE_WINDOW", 0),
];

/// Why the call is refused.
const NO_BONES: &str = "this vehicle's model is not loaded yet";

/// Check `call` of `native` for `resource`: the vehicle a window native is given must have its
/// model's bones, as `bones` reads them for the 16 bytes of its value (none: not known).
pub(super) fn check(
    resource: &str,
    native: &Native,
    call: &Call,
    bones: impl FnOnce(u128) -> Option<bool>,
) -> Result<(), String> {
    let Some(&(_, parameter)) = WINDOW_NATIVES.iter().find(|(name, _)| *name == native.name) else {
        return Ok(());
    };
    let Some(value) = entity_value(native, call.cells(), parameter) else {
        return Ok(());
    };
    if bones(value) != Some(false) {
        return Ok(());
    }
    let written = &native.parameters[parameter];
    Err(format!(
        "{}: argument {} (`{} {}`) from {resource} is refused: {NO_BONES}",
        native.name,
        parameter + 1,
        written.written,
        written.name
    ))
}

/// Whether the vehicle named by `value` has its model's bone table: through the game's own
/// lookup, then the entity's archetype. None when it is no vehicle the lookup finds, or the
/// table cannot be read.
///
/// # Safety
/// Inside the framework's script scope, on the game's main thread, in the frame tick (the
/// lookup takes the game's entity lock).
pub(crate) unsafe fn vehicle_bones(image: &romevi_game::image::Image, value: u128) -> Option<bool> {
    use romevi_game::entities::vehicle_bones::bones_loaded;
    use romevi_game::hooks::decode::Memory;
    use romevi_game::pools::{VEHICLE, field};
    // SAFETY: the caller's promise.
    let address = unsafe { romevi_game::hooks::entity_address(image, value) }?;
    if image.u8(address + field::KIND)? != VEHICLE {
        return None;
    }
    bones_loaded(image, address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_natives::{SCRATCH_BYTES, Scratch, marshal};
    use serde_json::json;

    /// `name` laid out with the vehicle `value` and window 0, then checked with what the fake
    /// game says of its bones.
    fn checked(name: &str, value: u128, says: Option<bool>) -> Result<(), String> {
        let native = romevi_natives::table().find(name).expect(name);
        let args = vec![json!(format!("{value:032X}")), json!(0)];
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &args, &mut scratch).map_err(|why| format!("{why:?}"))?;
        check("probe", native, &call, |given| {
            assert_eq!(given, value, "the vehicle's own value is looked up");
            says
        })
    }

    #[test]
    fn a_vehicle_without_its_bones_is_refused_naming_the_native() {
        let value = 0x1234_0000_0000_0000_0000_0000_0000_0042;
        for (name, _) in WINDOW_NATIVES {
            let refused = checked(name, value, Some(false)).unwrap_err();
            assert!(
                refused.starts_with(&format!("{name}: argument 1")),
                "{refused}"
            );
            assert!(
                refused.ends_with("from probe is refused: this vehicle's model is not loaded yet")
            );
        }
    }

    #[test]
    fn a_vehicle_with_its_bones_or_not_known_goes_to_the_game() {
        assert_eq!(
            checked("IS_VEHICLE_WINDOW_INTACT", 0x42, Some(true)),
            Ok(())
        );
        assert_eq!(checked("SMASH_VEHICLE_WINDOW", 0x42, None), Ok(()));
    }

    #[test]
    fn other_natives_are_not_looked_at() {
        let native = romevi_natives::table()
            .find("ROLL_DOWN_WINDOW")
            .expect("in the table");
        let args = vec![json!(format!("{:032X}", 0x42)), json!(0)];
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &args, &mut scratch).unwrap();
        assert_eq!(
            check("probe", native, &call, |_| panic!("not looked up")),
            Ok(())
        );
    }
}

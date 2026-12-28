// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives that read, break, open, shut, latch, lock or roll a vehicle's doors and windows, held
//! back from a vehicle whose model is not loaded yet (`romevi_game::entities::vehicle_bones`):
//! they need the model's bones.
//!
//! Before such a call, the vehicle argument is looked up with the game's own lookup and its
//! model's table read: a vehicle whose table reads as missing refuses the call. A value that
//! names no vehicle, or a table that cannot be read, is left to the native.

use romevi_natives::{Call, Native};

use super::seat_checks::entity_value;

/// The natives held, and the parameter that takes the vehicle in each. `SET_VEHICLE_DOOR_OPEN` is
/// not among them: no crash of it with a model still loading is known.
pub(super) const BONE_NATIVES: [(&str, usize); 13] = [
    ("IS_VEHICLE_WINDOW_INTACT", 0),
    ("SMASH_VEHICLE_WINDOW", 0),
    ("REMOVE_VEHICLE_WINDOW", 0),
    ("ROLL_DOWN_WINDOW", 0),
    ("ROLL_DOWN_WINDOWS", 0),
    ("ROLL_UP_WINDOW", 0),
    ("SET_VEHICLE_DOOR_LATCHED", 0),
    ("SET_VEHICLE_DOOR_CONTROL", 0),
    ("SET_VEHICLE_DOOR_SHUT", 0),
    ("SET_VEHICLE_DOORS_SHUT", 0),
    ("_FORCE_VEHICLE_DOORS_CLOSED", 0),
    ("_SET_CARGO_COMPARTMENT_OPEN", 0),
    ("_SET_CARGO_COMPARTMENT_LOCKED", 0),
];

/// Why the call is refused.
const NO_BONES: &str = "this vehicle's model is not loaded yet";

/// Check `call` of `native` for `resource`: the vehicle a door or window native is given must have its
/// model's bones, as `bones` reads them for the 16 bytes of its value (none: not known).
pub(super) fn check(
    resource: &str,
    native: &Native,
    call: &Call,
    bones: impl FnOnce(u128) -> Option<bool>,
) -> Result<(), String> {
    let Some(&(_, parameter)) = BONE_NATIVES.iter().find(|(name, _)| *name == native.name) else {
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
    use romevi_natives::{SCRATCH_BYTES, Scratch, marshal, prepare};
    use serde_json::json;

    /// A vehicle's value, as the game hands it.
    const VEHICLE: u128 = 0x1234_0000_0000_0000_0000_0000_0000_0042;

    /// `name` laid out with the vehicle `value` and zeros after it, then checked with what the
    /// fake game says of its bones.
    fn checked(name: &str, value: u128, says: Option<bool>) -> Result<(), String> {
        let native = romevi_natives::table().find(name).expect(name);
        let args = prepare(native, &[json!(format!("{value:032X}"))])?;
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &args, &mut scratch).map_err(|why| format!("{why:?}"))?;
        check("probe", native, &call, |given| {
            assert_eq!(given, value, "the vehicle's own value is looked up");
            says
        })
    }

    #[test]
    fn every_native_held_is_in_the_table_with_its_vehicle_there() {
        for (name, parameter) in BONE_NATIVES {
            let native = romevi_natives::table().find(name).expect(name);
            assert_eq!(native.parameters[parameter].written, "Vehicle", "{name}");
        }
    }

    #[test]
    fn a_vehicle_without_its_bones_is_refused_naming_the_native() {
        for (name, _) in BONE_NATIVES {
            let refused = checked(name, VEHICLE, Some(false)).unwrap_err();
            assert!(
                refused.starts_with(&format!("{name}: argument 1")),
                "{refused}"
            );
            assert!(
                refused.ends_with("from probe is refused: this vehicle's model is not loaded yet")
            );
        }
    }

    /// Bones that are there, or a value the lookup finds no vehicle for (or whose table cannot
    /// be read): the native runs.
    #[test]
    fn a_vehicle_with_its_bones_or_not_known_goes_to_the_game() {
        for (name, _) in BONE_NATIVES {
            assert_eq!(checked(name, VEHICLE, Some(true)), Ok(()), "{name}");
            assert_eq!(checked(name, VEHICLE, None), Ok(()), "{name}");
        }
    }

    #[test]
    fn other_natives_are_not_looked_at() {
        let native = romevi_natives::table()
            .find("SET_VEHICLE_DOOR_OPEN")
            .expect("in the table");
        let args = prepare(native, &[json!(format!("{VEHICLE:032X}"))]).unwrap();
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &args, &mut scratch).unwrap();
        assert_eq!(
            check("probe", native, &call, |_| panic!("not looked up")),
            Ok(())
        );
    }
}

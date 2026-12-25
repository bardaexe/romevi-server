// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives that put a ped into a vehicle, held back from a vehicle without seats.
//!
//! `SET_PED_INTO_VEHICLE` (`0x61E3F9C208A4F29D`, handler `+0x4BF8EA0`, worker `+0x4C03030`)
//! checks the seat number (`+0x51EDEB0`, `+0x4DB6390`), but not the seat component it finds:
//! `call +0x4EB3780` at `+0x4C030B4` and then `mov rcx,[rax+8]`. `TASK_WARP_PED_INTO_VEHICLE`
//! (`0xEE3A097B6582F6EB`, handler `+0x4BFA240`, worker `+0x2145EF0`) does the same
//! (`call +0x4EB3780` at `+0x2145F82`, `mov rcx,[r14+8]` at `+0x2145F93`). Some vehicles have no
//! seat component, and either native ends the game on one. `TASK_ENTER_VEHICLE` reaches the
//! lookup only through `+0x1A5F680`, which tests what it found (`+0x1A5FAA3`), so it is not
//! held here.
//!
//! Before such a call, the vehicle argument is looked up with the game's own lookup and its
//! seat component read from the game's tables (`romevi_game::pools`): a vehicle without one
//! refuses the call. A value that names no vehicle is left to the native, which tests that.

use romevi_natives::{Call, Native};

/// The natives held, and the parameter that takes the vehicle in each.
pub(super) const SEAT_NATIVES: [(&str, usize); 2] = [
    ("SET_PED_INTO_VEHICLE", 1),
    ("TASK_WARP_PED_INTO_VEHICLE", 1),
];

/// Why the call is refused.
const NO_SEATS: &str = "this vehicle has no seats";

/// What the game says of a vehicle argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seats {
    /// A vehicle with a seat component.
    Some,
    /// A vehicle without one.
    None,
    /// Not a vehicle the lookup finds: the native tests that itself.
    Unknown,
}

/// Check `call` of `native` for `resource`: the vehicle a seat native is given must have seats,
/// as `seats` reads them for the 16 bytes of its value.
pub(super) fn check(
    resource: &str,
    native: &Native,
    call: &Call,
    seats: impl FnOnce(u128) -> Seats,
) -> Result<(), String> {
    let Some(&(_, parameter)) = SEAT_NATIVES.iter().find(|(name, _)| *name == native.name) else {
        return Ok(());
    };
    let Some(value) = entity_value(native, call.cells(), parameter) else {
        return Ok(());
    };
    if seats(value) != Seats::None {
        return Ok(());
    }
    let written = &native.parameters[parameter];
    Err(format!(
        "{}: argument {} (`{} {}`) from {resource} is refused: {NO_SEATS}",
        native.name,
        parameter + 1,
        written.written,
        written.name
    ))
}

/// The two cells of entity parameter `parameter`, low half first.
pub(super) fn entity_value(native: &Native, cells: &[u64], parameter: usize) -> Option<u128> {
    let at: usize = native.parameters[..parameter]
        .iter()
        .map(|parameter| parameter.kind.cells())
        .sum();
    let (low, high) = (*cells.get(at)?, *cells.get(at + 1)?);
    Some(u128::from(low) | u128::from(high) << 64)
}

/// What the game says of the vehicle named by `value`: through its own lookup, then the seat
/// component of the entity's handle.
///
/// # Safety
/// Inside the framework's script scope, on the game's main thread, in the frame tick (the
/// lookup takes the game's entity lock).
pub(super) unsafe fn seats(image: &romevi_game::image::Image, value: u128) -> Seats {
    use romevi_game::hooks::decode::Memory;
    use romevi_game::pools::{VEHICLE, field, seat_component};
    // SAFETY: the caller's promise.
    let Some(address) = (unsafe { romevi_game::hooks::entity_address(image, value) }) else {
        return Seats::Unknown;
    };
    let (Some(kind), Some(handle)) = (
        image.u8(address + field::KIND),
        image.u32(address + field::HANDLE),
    ) else {
        return Seats::Unknown;
    };
    if kind != VEHICLE {
        return Seats::Unknown;
    }
    let table = image.base + romevi_game::hooks::sites::COMPONENTS;
    match seat_component(image, table, handle) {
        Some(_) => Seats::Some,
        None => Seats::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_natives::{SCRATCH_BYTES, Scratch, marshal};
    use serde_json::json;

    fn native(name: &str) -> &'static Native {
        romevi_natives::table().find(name).expect(name)
    }

    /// `native` laid out with a ped, the vehicle `value` and the rest 0, then checked with what
    /// the fake pools say.
    fn checked(name: &str, value: u128, says: Seats) -> Result<(), String> {
        let native = native(name);
        let entity = |value: u128| json!(format!("{value:032X}"));
        let args: Vec<_> = native
            .parameters
            .iter()
            .enumerate()
            .map(|(index, parameter)| match (index, parameter.kind) {
                (1, _) => entity(value),
                (_, romevi_natives::Kind::Guid) => entity(7),
                (_, romevi_natives::Kind::Float) => json!(0.0),
                _ => json!(0),
            })
            .collect();
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &args, &mut scratch).map_err(|why| format!("{why:?}"))?;
        check("probe", native, &call, |given| {
            assert_eq!(given, value, "the vehicle's own value is looked up");
            says
        })
    }

    #[test]
    fn a_vehicle_without_seats_is_refused_naming_the_native() {
        let value = 0x1234_0000_0000_0000_0000_0000_0000_0042;
        let refused = checked("SET_PED_INTO_VEHICLE", value, Seats::None).unwrap_err();
        assert!(
            refused.starts_with("SET_PED_INTO_VEHICLE: argument 2"),
            "{refused}"
        );
        assert!(refused.ends_with("from probe is refused: this vehicle has no seats"));
        assert!(checked("TASK_WARP_PED_INTO_VEHICLE", value, Seats::None).is_err());
    }

    #[test]
    fn a_vehicle_with_seats_or_none_found_goes_to_the_game() {
        assert_eq!(checked("SET_PED_INTO_VEHICLE", 0x42, Seats::Some), Ok(()));
        assert_eq!(
            checked("TASK_WARP_PED_INTO_VEHICLE", 0x42, Seats::Unknown),
            Ok(())
        );
    }

    #[test]
    fn other_natives_are_not_looked_at() {
        let native = native("TASK_ENTER_VEHICLE");
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let guid = |value: u128| json!(format!("{value:032X}"));
        let args = vec![guid(1), guid(2), json!(0), json!(0), json!(0.0), json!(0)];
        let call = marshal(native, &args, &mut scratch).unwrap();
        assert_eq!(
            check("probe", native, &call, |_| panic!("not looked up")),
            Ok(())
        );
    }
}

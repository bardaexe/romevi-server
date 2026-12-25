// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Tests of the entity kind a native's first argument is held to (`entity_kinds`).

use serde_json::{Value, json};

use crate::entity_kinds::{EntityKind, HELD, check_entity_kind};
use crate::index_limit_tests::named;
use crate::{Kind, Native, SCRATCH_BYTES, Scratch, marshal};

/// The entity a test gives first.
const GIVEN: u128 = 0x0000_0001_0000_0002_0000_0003_0000_0004;

/// Arguments for `native`: `GIVEN` first, then plain ones.
fn arguments(native: &Native) -> Vec<Value> {
    let mut arguments = crate::index_limit_tests::plain_arguments(native);
    arguments[0] = json!(format!("{GIVEN:032X}"));
    arguments
}

/// `name` laid out with `GIVEN` first and checked with what the game says of it.
fn checked(name: &str, says: Option<EntityKind>) -> Result<(), String> {
    let native = named(name);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, &arguments(native), &mut scratch).expect(name);
    check_entity_kind("probe", native, &call, |value| {
        assert_eq!(value, GIVEN, "the first argument's own 16 bytes");
        says
    })
}

#[test]
fn every_held_native_takes_that_kind_first_and_can_be_called() {
    for &(name, kind) in HELD {
        let native = named(name);
        assert!(native.refusal().is_none(), "{name}");
        let first = &native.parameters[0];
        assert_eq!(first.kind, Kind::Guid, "{name}");
        let written = match kind {
            EntityKind::Ped => "Ped",
            EntityKind::Vehicle => "Vehicle",
            EntityKind::Object => "Object",
        };
        assert_eq!(first.written, written, "{name}");
        assert!(native.entity_kind_note().unwrap().contains(kind.noun()));
    }
}

#[test]
fn only_an_entity_of_its_kind_that_is_there_goes_to_a_held_native() {
    let kinds = [EntityKind::Ped, EntityKind::Vehicle, EntityKind::Object];
    for &(name, kind) in HELD {
        for given in kinds {
            assert_eq!(checked(name, Some(given)).is_ok(), given == kind, "{name}");
        }
        // An entity that is gone, or none at all.
        assert!(checked(name, None).is_err(), "{name}");
    }
    let refused = checked("SET_TAXI_LIGHTS", Some(EntityKind::Ped)).unwrap_err();
    assert_eq!(
        refused,
        "SET_TAXI_LIGHTS: argument 1 (`Vehicle vehicle`) from probe is refused: it is not a \
         vehicle in this player's game"
    );
}

#[test]
fn other_natives_are_asked_about_anything() {
    for name in [
        "IS_PED_A_PLAYER",
        "IS_PED_IN_ANY_VEHICLE",
        "SET_ENTITY_HEADING",
    ] {
        let native = named(name);
        assert_eq!(native.first_entity_kind(), None, "{name}");
        assert!(native.entity_kind_note().is_none(), "{name}");
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        let call = marshal(native, &arguments(native), &mut scratch).expect(name);
        let looked_up = |_| panic!("not looked up");
        assert_eq!(check_entity_kind("probe", native, &call, looked_up), Ok(()));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Tests of the entity kind a native's first argument is held to (`entity_kinds`).

use serde_json::{Value, json};

use crate::entity_kinds::{EntityKind, check_entity_kind};
use crate::{Kind, Native, SCRATCH_BYTES, Scratch, marshal, table};

/// The entity a test gives first.
const GIVEN: u128 = 0x0000_0001_0000_0002_0000_0003_0000_0004;

fn native(name: &str) -> &'static Native {
    table().find(name).unwrap_or_else(|| panic!("{name}"))
}

/// Arguments for `native`: `GIVEN` first, then zeros.
fn arguments(native: &Native) -> Vec<Value> {
    native
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| match parameter.kind {
            Kind::Guid if index == 0 => json!(format!("{GIVEN:032X}")),
            Kind::Guid => json!(null),
            Kind::Float => json!(0.0),
            Kind::Bool => json!(false),
            Kind::Vector => json!({"x": 0.0, "y": 0.0, "z": 0.0}),
            _ => json!(0),
        })
        .collect()
}

/// `name` laid out with `GIVEN` first and checked with what the game says of it.
fn checked(name: &str, says: Option<EntityKind>) -> Result<(), String> {
    let native = native(name);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, &arguments(native), &mut scratch).expect(name);
    check_entity_kind("probe", native, &call, |value| {
        assert_eq!(
            value, GIVEN,
            "the first argument's own 16 bytes are looked up"
        );
        says
    })
}

/// Natives that fault in the game on an entity of another kind, and the kind each takes.
const HELD: &[(&str, EntityKind)] = &[
    ("SET_TAXI_LIGHTS", EntityKind::Vehicle),
    ("SET_VEHICLE_TURRET_SPEED_THIS_FRAME", EntityKind::Vehicle),
    ("SET_OBJECT_FORCE_VEHICLES_TO_AVOID", EntityKind::Object),
    ("IS_USING_SLIPSTREAM", EntityKind::Ped),
];

#[test]
fn natives_known_to_fault_on_another_kind_are_held_to_theirs() {
    for &(name, kind) in HELD {
        assert_eq!(native(name).first_entity_kind(), Some(kind), "{name}");
    }
}

#[test]
fn an_entity_of_another_kind_is_refused_naming_the_native_and_both_kinds() {
    let refused = checked("SET_TAXI_LIGHTS", Some(EntityKind::Ped)).unwrap_err();
    assert!(
        refused.starts_with("SET_TAXI_LIGHTS: argument 1 (`Vehicle vehicle`) from probe"),
        "{refused}"
    );
    assert!(
        refused.contains("it is a person, and this native takes a vehicle"),
        "{refused}"
    );
    for &(name, kind) in HELD {
        for other in [EntityKind::Ped, EntityKind::Vehicle, EntityKind::Object] {
            assert_eq!(checked(name, Some(other)).is_err(), other != kind, "{name}");
        }
    }
}

#[test]
fn an_entity_the_game_does_not_find_or_does_not_know_goes_to_the_native() {
    for &(name, _) in HELD {
        assert_eq!(checked(name, None), Ok(()), "{name}");
    }
}

#[test]
fn a_type_no_name_agrees_with_is_not_held() {
    // Typed `Object` and named `entity`: the type may be a guess.
    let guessed = native("NETWORK_USE_LOGARITHMIC_BLENDING_THIS_FRAME");
    assert_eq!(guessed.parameters[0].written, "Object");
    assert_eq!(guessed.first_entity_kind(), None);
    // The parameter's name agrees, though the native's does not.
    assert_eq!(
        native("SET_TRAIN_SPEED").first_entity_kind(),
        Some(EntityKind::Vehicle)
    );
}

#[test]
fn natives_that_take_any_entity_first_are_not_looked_up() {
    let any = native("SET_ENTITY_HEADING");
    assert_eq!(any.parameters[0].written, "Entity");
    assert_eq!(any.first_entity_kind(), None);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(any, &arguments(any), &mut scratch).unwrap();
    assert_eq!(
        check_entity_kind("probe", any, &call, |_| panic!("not looked up")),
        Ok(())
    );
}

#[test]
fn every_held_native_takes_its_entity_in_the_first_two_cells() {
    for native in table().all() {
        if let Some(kind) = native.first_entity_kind() {
            let first = &native.parameters[0];
            assert_eq!(first.kind, Kind::Guid, "{}", native.name);
            assert!(
                matches!(
                    (kind, first.written),
                    (EntityKind::Ped, "Ped")
                        | (EntityKind::Vehicle, "Vehicle")
                        | (EntityKind::Object, "Object")
                ),
                "{}",
                native.name
            );
        }
    }
}

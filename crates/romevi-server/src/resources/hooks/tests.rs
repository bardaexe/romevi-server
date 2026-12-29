// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{EntityHooks, Notice};
use romevi_session::resource::Event;
use serde_json::{Value as Json, json};

fn event(name: &str, body: Json) -> Event {
    Event::new(name, vec![body]).expect("a valid event")
}

/// Every event an entity hook hears is read into the notice of its hook.
#[test]
fn each_entity_event_is_read_into_the_notice_of_its_hook() {
    let heard = [
        (
            "romevi:entityCreated",
            json!({"entity": 7}),
            "Entity.OnCreated",
        ),
        (
            "romevi:entityRemoved",
            json!({"entity": 7}),
            "Entity.OnRemoved",
        ),
        (
            "romevi:entitySimulatorChanged",
            json!({}),
            "Entity.OnSimulatorChanged",
        ),
        ("romevi:vehicleProposed", json!({}), "Vehicle.OnProposed"),
        ("romevi:enteringVehicle", json!({}), "Vehicle.OnEntering"),
        ("romevi:enteredVehicle", json!({}), "Vehicle.OnEntered"),
        ("romevi:leftVehicle", json!({}), "Vehicle.OnLeft"),
        ("romevi:pedLeftVehicle", json!({}), "Vehicle.OnPedLeft"),
        ("romevi:vehicleDestroyed", json!({}), "Vehicle.OnDestroyed"),
        (
            "romevi:vehiclePlateChanged",
            json!({}),
            "Vehicle.OnPlateChanged",
        ),
        (
            "romevi:vehiclePartsChanged",
            json!({}),
            "Vehicle.OnPartsChanged",
        ),
        (
            "romevi:vehicleConditionChanged",
            json!({}),
            "Vehicle.OnConditionChanged",
        ),
        (
            "romevi:vehicleAlarmChanged",
            json!({}),
            "Vehicle.OnAlarmChanged",
        ),
        ("romevi:vehicleFilledUp", json!({}), "Vehicle.OnFilledUp"),
        ("romevi:pedDamaged", json!({}), "Ped.OnDamaged"),
        ("romevi:pedDied", json!({}), "Ped.OnDied"),
        ("romevi:pedTaskEnded", json!({}), "Ped.OnTaskEnded"),
        ("romevi:pedRevived", json!({}), "Ped.OnRevived"),
        ("romevi:pickingUp", json!({}), "Pickup.OnPickingUp"),
        ("romevi:pickupCollected", json!({}), "Pickup.OnCollected"),
        ("romevi:pickupRespawned", json!({}), "Pickup.OnRespawned"),
    ];
    for (name, body, hook) in heard {
        let notice = Notice::read(&event(name, body)).unwrap_or_else(|| panic!("{name} is read"));
        assert_eq!(notice.hook(), hook, "{name}");
    }
}

/// An event no entity hook hears, one without a body, and a creation or removal without its
/// entity are no notice.
#[test]
fn other_events_and_ones_missing_their_entity_are_no_notice() {
    assert_eq!(Notice::read(&event("romevi:teleport", json!({}))), None);
    let bare = Event::new("romevi:pedDied", Vec::new()).expect("a valid event");
    assert_eq!(Notice::read(&bare), None);
    assert_eq!(
        Notice::read(&event("romevi:entityCreated", json!({}))),
        None
    );
    assert_eq!(
        Notice::read(&event("romevi:entityRemoved", json!({"reason": "x"}))),
        None
    );
}

/// A creation teaches what the entity is, so its removal still says it; after the removal it is
/// forgotten.
#[test]
fn an_entity_is_remembered_from_its_creation_until_its_removal() {
    let mut hooks = EntityHooks::default();
    let created = event(
        "romevi:entityCreated",
        json!({"entity": 9, "kind": "ped", "model": 42, "creator": "garage"}),
    );
    let (hook, arguments) = hooks
        .translate(None, Notice::read(&created).expect("a notice"), 0)
        .expect("a hook");
    assert_eq!(hook, "Entity.OnCreated");
    assert_eq!(
        arguments,
        vec![
            json!({"id": 9, "kind": "ped", "model": 42}),
            json!("garage")
        ]
    );
    let removed = event(
        "romevi:entityRemoved",
        json!({"entity": 9, "reason": "deleted"}),
    );
    let (_, arguments) = hooks
        .translate(None, Notice::read(&removed).expect("a notice"), 0)
        .expect("a hook");
    assert_eq!(
        arguments,
        vec![
            json!({"id": 9, "kind": "ped", "model": 42}),
            json!("deleted")
        ]
    );
    let again = event("romevi:vehicleDestroyed", json!({"vehicle": 9}));
    let (_, arguments) = hooks
        .translate(None, Notice::read(&again).expect("a notice"), 0)
        .expect("a hook");
    assert_eq!(arguments, vec![json!({"id": 9})]);
}

/// A door is no entity a hook names; a player's game gives the player as the second argument.
#[test]
fn a_door_has_no_hook_and_the_player_comes_from_the_source() {
    let mut hooks = EntityHooks::default();
    let door = event("romevi:entityCreated", json!({"entity": 3, "kind": "door"}));
    assert!(
        hooks
            .translate(None, Notice::read(&door).expect("a notice"), 0)
            .is_none()
    );
    let picking = event("romevi:pickingUp", json!({"pickup": 5}));
    let (_, arguments) = hooks
        .translate(None, Notice::read(&picking).expect("a notice"), 2)
        .expect("a hook");
    assert_eq!(arguments, vec![json!({"id": 5}), json!(2)]);
}

/// An alarm's change gives the vehicle, whether it sounds, why, and the player whose game said
/// it last (nil for a resource's or the server's own).
#[test]
fn an_alarm_s_change_names_the_vehicle_the_reason_and_the_player_last() {
    let mut hooks = EntityHooks::default();
    let went_off = event(
        "romevi:vehicleAlarmChanged",
        json!({"vehicle": 9, "on": true, "reason": "game"}),
    );
    let (hook, arguments) = hooks
        .translate(None, Notice::read(&went_off).expect("a notice"), 4)
        .expect("a hook");
    assert_eq!(hook, "Vehicle.OnAlarmChanged");
    assert_eq!(
        arguments,
        vec![json!({"id": 9}), json!(true), json!("game"), json!(4)]
    );
    let timed_out = event(
        "romevi:vehicleAlarmChanged",
        json!({"vehicle": 9, "on": false, "reason": "timeout"}),
    );
    let (_, arguments) = hooks
        .translate(None, Notice::read(&timed_out).expect("a notice"), 0)
        .expect("a hook");
    assert_eq!(
        arguments,
        vec![json!({"id": 9}), json!(false), json!("timeout"), Json::Null]
    );
}

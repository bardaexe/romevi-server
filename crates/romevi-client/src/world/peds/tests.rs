// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use serde_json::json;

use romevi_session::order::RELATIONSHIPS;

/// The relationship table in `order`, read as the session thread reads it.
fn read_relations(order: &Option<romevi_session::Order>) -> Option<super::orders::Relations> {
    order.as_ref().and_then(super::orders::read_relations)
}

#[test]
fn the_relationship_table_is_read_and_nothing_else() {
    let event = crate::world::order_from(
        RELATIONSHIPS,
        json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], [0, 1, 1]]}),
    );
    assert_eq!(
        read_relations(&event),
        Some((vec![1], vec![(5, 1, 2), (0, 1, 1)]))
    );
    // A table with a row that is not one is not taken at all.
    let malformed = crate::world::order_from(
        RELATIONSHIPS,
        json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], ["x"]]}),
    );
    assert_eq!(read_relations(&malformed), None);
    let other = crate::world::order_from(
        romevi_session::order::REFUSED,
        json!({"target": 2, "code": 1}),
    );
    assert_eq!(read_relations(&other), None);
}

#[test]
fn a_ped_s_turn_reaches_the_game_in_radians() {
    let arguments = super::tasks::turning(json!("0A"), 270.0);
    let heading = arguments[1].as_f64().unwrap();
    assert!((heading - 1.5 * std::f64::consts::PI).abs() < 1e-5);
}

#[test]
fn a_flight_and_cowering_are_called_with_the_game_s_plain_arguments() {
    use super::tasks::{cower_arguments, flee_arguments};
    let (ped, other) = (crate::game::entity(7), crate::game::entity(9));
    assert_eq!(
        flee_arguments(ped.clone(), other.clone()),
        [ped.clone(), other, json!(0), json!(0)]
    );
    // From nobody in particular: the null ped is two cells of 0.
    assert_eq!(
        cower_arguments(ped.clone()),
        [ped, json!(-1), serde_json::Value::Null, json!(0)]
    );
    let table = romevi_natives::table();
    for (name, arguments) in [
        (
            "TASK_FLEE_PED",
            flee_arguments(crate::game::entity(7), crate::game::entity(9)).to_vec(),
        ),
        (
            "TASK_COWER",
            cower_arguments(crate::game::entity(7)).to_vec(),
        ),
    ] {
        let native = table.find(name).expect("in the natives table");
        romevi_natives::prepare(native, &arguments)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    }
}

#[test]
fn a_shared_ped_s_animation_carries_its_bone_filter_only_when_it_has_one() {
    use romevi_game::spawn::{ScriptedAnim, anim_field};
    use romevi_session::entity::Task;
    let task = |filter: u32| Task::Animation {
        dictionary: "a@b".into(),
        name: "idle".into(),
        flags: 1,
        duration: -1,
        ai_flags: 1,
        ik_flags: 0,
        blend_in_ms: 125,
        blend_out_ms: 125,
        filter,
    };
    let at_filter = |block: ScriptedAnim| {
        let bytes = &block.0[anim_field::FILTER..anim_field::FILTER + 4];
        u32::from_le_bytes(bytes.try_into().unwrap())
    };
    let filtered = super::tasks::animation(&task(0x0F11_7E25)).unwrap();
    assert_eq!(at_filter(filtered), 0x0F11_7E25);
    let plain = super::tasks::animation(&task(0)).unwrap();
    assert_eq!(at_filter(plain), ScriptedAnim::ONE.to_bits());
}

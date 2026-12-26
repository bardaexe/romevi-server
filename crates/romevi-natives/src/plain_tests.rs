// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The arguments read as whole numbers ([`super::plain`]): which there are, and that a call takes them.

use super::plain::{SOURCE, mark, read_line};
use super::*;
use serde_json::{Value, json};

/// What the list holds: natives, arguments, and the hash of its text. Whoever writes it anew
/// (`tools/natives/plain_numbers.py`) looks at what changed and writes these anew.
const NATIVES: usize = 2_734;
const ARGUMENTS: u32 = 3_751;
const TEXT: u32 = 0x7A12_B594;

/// A hash that a script gave as an `int` and a game refused by chance.
const HASH: u32 = 0x244D_C378;
/// The bone's native, with an entity and a bone.
const BONE: &str = "_GET_INDEX_OF_ENTITY_BONE";

/// Parameters whose cell holds an object of the game's, by native and index: not a whole number.
const OBJECTS: [(&str, &[usize]); 10] = [
    ("_INSERT_LIST_MENU_ITEM", &[0]),
    ("_INSERT_LIST_MENU_ITEM_WITH_SUBTEXT", &[0, 1]),
    ("TASK_LOOK_AT_ENTITY", &[1, 2]),
    ("_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_AT_COORDS", &[3]),
    ("_ADD_PLAYER_INTERACTIVE_FOCUS_PRESET_AT_COORDS", &[3]),
    ("_ADD_PLAYER_INTERACTIVE_FOCUS_PRESET_ON_ENTITY", &[3]),
    ("_REGISTER_GLOBAL_SAVE_DATA", &[0, 1]),
    ("_REGISTER_SAVE_DATA_STRUCT", &[0, 1]),
    ("_REGISTER_SAVE_DATA_WRAPPED", &[0, 1]),
    ("_SUBMIT_SCRIPT_EVENT", &[0]),
];

/// The numbers a call of `native` with `args` lists.
fn listed(native: &Native, args: &[Value]) -> Vec<(usize, u32)> {
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, args, &mut scratch).unwrap();
    call.numbers().collect()
}

#[test]
fn the_list_changes_only_on_purpose() {
    let text: String = SOURCE.lines().flat_map(|line| [line, "\n"]).collect();
    let entries = || SOURCE.lines().filter_map(read_line);
    let arguments: u32 = entries().map(|(_, (_, cells))| cells.count_ones()).sum();
    let found = (entries().count(), arguments, hash::joaat(&text));
    assert_eq!(found, (NATIVES, ARGUMENTS, TEXT));
}

#[test]
fn a_bone_s_id_is_a_plain_number_and_keeps_its_bits() {
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let bone = table().find(BONE).unwrap();
    for (given, cell) in [(json!(HASH), HASH), (json!(-1), u32::MAX)] {
        let call = marshal(bone, &[Value::Null, given], &mut scratch).unwrap();
        assert_eq!(call.cells()[2], u64::from(cell));
        assert_eq!(call.numbers().count(), 0);
        // On another executable every number is looked at.
        assert_eq!(call.every_number().collect::<Vec<_>>(), [(1, cell)]);
    }
}

/// Not in the list: treated as before, whatever the row says. An `Any` always is.
#[test]
fn a_new_row_or_another_label_is_not_in_the_list_by_itself() {
    let bone = table().find(BONE).unwrap();
    for confidence in ["traced", "traced-descriptive", "vise:named"] {
        let mut row = [Native {
            hash: 0x5EED_0000_0000_0003,
            confidence,
            plain_cells: 0,
            ..bone.clone()
        }];
        assert_eq!(mark(&mut row, SOURCE), 0);
        assert_eq!(listed(&row[0], &[Value::Null, json!(HASH)]), [(1, HASH)]);
    }
}

#[test]
fn every_entry_is_an_int_of_a_native_resources_may_call() {
    for (hash, (offset, cells)) in SOURCE.lines().filter_map(read_line) {
        let native = table().by_hash(hash).expect("a native of the table");
        assert_eq!(native.offset, offset, "{}", native.name);
        assert!(native.refusal().is_none(), "{}", native.name);
        assert_eq!(native.plain_cells, cells, "{}", native.name);
        let ints = (0..native.parameters.len()).filter(|index| native.reads_plain_number(*index));
        assert_eq!(ints.count(), cells.count_ones() as usize, "{}", native.name);
    }
}

#[test]
fn what_resources_may_not_call_stays_so() {
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let mut refused = 0;
    for native in table()
        .all()
        .iter()
        .filter(|native| native.refusal().is_some())
    {
        refused += 1;
        assert_eq!(native.plain_cells, 0, "{}", native.name);
        let args = vec![json!(0); native.parameters.len()];
        assert!(
            marshal(native, &args, &mut scratch).is_err(),
            "{}",
            native.name
        );
    }
    assert!(refused > 0);
}

#[test]
fn an_object_of_the_game_s_is_no_whole_number() {
    for (name, indexes) in OBJECTS {
        let native = table().find(name).unwrap();
        for index in indexes.iter().copied() {
            assert_ne!(native.parameters[index].kind, Kind::Int32, "{name}");
            assert!(!native.reads_plain_number(index), "{name}");
        }
        if native.refusal().is_some() {
            continue;
        }
        // A number is still looked at, and nothing but a number is taken.
        let args = |given: Value| -> Vec<Value> {
            let simple = |(index, parameter): (usize, &Parameter)| match parameter.kind {
                _ if indexes.contains(&index) => given.clone(),
                Kind::Bool => json!(false),
                Kind::Guid => Value::Null,
                _ => json!(0),
            };
            native.parameters.iter().enumerate().map(simple).collect()
        };
        let numbers = listed(native, &args(json!(HASH)));
        for index in indexes {
            assert!(numbers.contains(&(*index, HASH)), "{name}");
        }
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        for other in [json!("words"), json!({ "out": "int" }), json!(1.5)] {
            assert!(
                marshal(native, &args(other), &mut scratch).is_err(),
                "{name}"
            );
        }
    }
}

#[test]
fn another_handler_or_a_native_resources_may_not_call_is_not_marked() {
    let bone = table().find(BONE).unwrap();
    let line = |offset: u64| format!("{:X}\t{offset:X}\t4", bone.hash);
    let fresh = Native {
        plain_cells: 0,
        ..bone.clone()
    };
    let mut same = [fresh.clone()];
    assert_eq!(mark(&mut same, &line(bone.offset)), 1);
    assert!(same[0].reads_plain_number(1));
    let mut moved = [fresh.clone()];
    assert_eq!(mark(&mut moved, &line(bone.offset + 0x10)), 0);
    assert!(!moved[0].reads_plain_number(1));
    let mut kept = [Native {
        framework_only: true,
        ..fresh
    }];
    assert_eq!(mark(&mut kept, &line(bone.offset)), 0);
}

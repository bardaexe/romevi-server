// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which numbers a call lists for the game's check against memory ([`Call::numbers`]): an `int`
//! of a native whose handler was read is a plain number and is not listed; `Any`, handles and
//! the `int`s of natives not read yet are.

use super::*;
use serde_json::{Value, json};

/// A named, callable native of `confidence` taking `parameters` (`(written, name)`).
fn synthetic(confidence: &'static str, parameters: &[(&'static str, &'static str)]) -> Native {
    Native {
        hash: 0x5EED_0000_0000_0002,
        offset: 0,
        namespace: "MISC",
        name: "SYNTHETIC",
        confidence,
        parameters: parameters
            .iter()
            .map(|(written, name)| Parameter {
                name,
                written,
                kind: Kind::of(written),
                layout: None,
            })
            .collect(),
        returns: "void",
        result: None,
        result_cells: 0,
        aliases: Vec::new(),
        denied: false,
        framework_only: false,
        pools: Vec::new(),
    }
}

/// The numbers `native`'s call with `args` lists for the check against memory.
fn checked(native: &Native, args: &[Value]) -> Vec<(usize, u32)> {
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, args, &mut scratch).unwrap();
    call.numbers().collect()
}

/// A hash a script once gave as an `int`, which the game refused as an address in use.
const HASH_TAKEN_FOR_AN_ADDRESS: u32 = 0x244D_C378;

#[test]
fn an_int_whose_handler_was_read_is_not_checked_against_memory() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    // (Entity entity, int bone), `traced`: the bone's cell is read as a dword.
    let bone = table.find("_GET_INDEX_OF_ENTITY_BONE").unwrap();
    assert_eq!(bone.confidence, "traced");
    assert!(bone.reads_number(1));
    let call = marshal(
        bone,
        &[Value::Null, json!(HASH_TAKEN_FOR_AN_ADDRESS)],
        &mut scratch,
    )
    .unwrap();
    assert_eq!(call.cells()[2], u64::from(HASH_TAKEN_FOR_AN_ADDRESS));
    assert_eq!(call.numbers().count(), 0);
    drop(call);
    // A negative number keeps its 32 bits, as before.
    let call = marshal(bone, &[Value::Null, json!(-1)], &mut scratch).unwrap();
    assert_eq!(call.cells()[2], 0xFFFF_FFFF);
    assert_eq!(call.numbers().count(), 0);
}

#[test]
fn an_int_of_a_native_not_read_yet_is_still_checked() {
    let proposed = synthetic("vise:proposed", &[("int", "value")]);
    assert!(!proposed.reads_number(0));
    assert_eq!(
        checked(&proposed, &[json!(0x7FF6_1234_5678u64)]),
        [(0, 0x1234_5678)]
    );
}

#[test]
fn any_and_handles_stay_checked_in_a_read_native() {
    let native = synthetic("traced", &[("Any", "value"), ("Blip", "blip")]);
    assert!(!native.reads_number(0));
    assert!(!native.reads_number(1));
    assert_eq!(checked(&native, &[json!(7), json!(9)]), [(0, 7), (1, 9)]);
}

#[test]
fn an_int_of_either_read_confidence_is_a_plain_number() {
    for confidence in ["traced", "traced-descriptive"] {
        let native = synthetic(confidence, &[("int", "value")]);
        assert!(native.cells_read(), "{confidence}");
        assert!(native.reads_number(0), "{confidence}");
        assert_eq!(checked(&native, &[json!(7)]), [], "{confidence}");
    }
}

#[test]
fn only_an_int_is_taken_as_a_plain_number() {
    let native = synthetic(
        "traced",
        &[
            ("Hash", "hash"),
            ("BOOL", "flag"),
            ("int*", "out"),
            ("float", "amount"),
            ("int", "value"),
        ],
    );
    let read: Vec<bool> = (0..native.parameters.len())
        .map(|index| native.reads_number(index))
        .collect();
    assert_eq!(read, [false, false, false, false, true]);
}

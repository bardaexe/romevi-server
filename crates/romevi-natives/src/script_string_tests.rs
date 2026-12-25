// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `ScriptString` parameters through `prepare` and `marshal`: the object the handler gets, the
//! limits, and the scratch it lives in. Synthetic natives, so nothing depends on the table.

use super::script_string::{
    CAPACITY_AT, CHARACTER_KIND, CHARACTERS_AT, COUNT_AT, ELEMENT_BYTES_AT, ELEMENT_KIND_AT,
    read_as_handler,
};
use super::*;
use serde_json::{Value, json};

/// A named, callable native taking `parameters` (`(written, name)`), returning nothing.
fn synthetic(parameters: &[(&'static str, &'static str)]) -> Native {
    Native {
        hash: 0x5EED_0000_0000_0001,
        offset: 0,
        namespace: "MISC",
        name: "SYNTHETIC",
        confidence: "traced",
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

/// What the game's handler reads from the call's first cell.
fn handler_reads(call: &Call) -> Vec<u8> {
    // SAFETY: the cell is the address of the call's own object, alive while `call` is.
    unsafe { read_as_handler(call.cells()[0]) }.expect("an object")
}

/// A text of `len` bytes whose every byte has the flag bit the handlers test clear.
fn text_of(len: usize) -> String {
    "x".repeat(len)
}

fn header_u32(cell: u64, at: usize) -> u32 {
    // SAFETY: `cell` is a live object of at least its header and NUL.
    unsafe { ((cell as usize + at) as *const u32).read_unaligned() }
}

#[test]
fn the_type_is_one_cell_of_its_own_kind() {
    assert_eq!(Kind::of("ScriptString"), Kind::ScriptString);
    assert_eq!(Kind::ScriptString.cells(), 1);
    assert_eq!(Kind::of("const char*"), Kind::Text);
}

#[test]
fn the_handler_reads_back_exactly_what_was_given() {
    let native = synthetic(&[("ScriptString", "text")]);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for text in [
        String::new(),
        "hello".into(),
        text_of(20),
        text_of(41),
        text_of(MAX_TEXT),
        "Grüße, 東京 🚗".into(),
    ] {
        for wire in [
            prepare(&native, &[json!(text)]).unwrap(),
            prepare_exact(&native, &[json!(text)]).unwrap(),
        ] {
            let call = marshal(&native, &wire, &mut scratch).unwrap();
            assert_eq!(handler_reads(&call), text.as_bytes());
            assert_eq!(
                header_u32(call.cells()[0], COUNT_AT) as usize,
                text.len(),
                "the count is the byte length"
            );
        }
    }

    // Plain characters (`const char*`) are not what such a handler reads: a long text comes
    // back as its tail past the header's size, not as itself.
    let plain = synthetic(&[("const char*", "text")]);
    let long = text_of(41);
    let call = marshal(&plain, &[json!(long)], &mut scratch).unwrap();
    assert_ne!(handler_reads(&call), long.as_bytes());
}

#[test]
fn what_is_not_a_short_enough_string_is_refused_on_both_ends() {
    let native = synthetic(&[("ScriptString", "text")]);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for given in [
        json!(text_of(MAX_TEXT + 1)),
        json!("a\0b"),
        json!(7),
        Value::Null,
        json!({"text": "x"}),
    ] {
        for refusal in [
            prepare(&native, std::slice::from_ref(&given)).unwrap_err(),
            prepare_exact(&native, std::slice::from_ref(&given)).unwrap_err(),
        ] {
            assert!(
                refusal.contains("a string of at most 4096 bytes"),
                "{refusal}"
            );
        }
        assert!(matches!(
            marshal(&native, &[given], &mut scratch),
            Err(Failure::Refused(_))
        ));
        assert_eq!(scratch.used(), 0);
    }
}

#[test]
fn the_object_is_aligned_in_the_scratch_and_no_script_number() {
    // Not read yet, so its `int` is a script number checked against memory.
    let native = Native {
        confidence: "vise:proposed",
        ..synthetic(&[("ScriptString", "text"), ("int", "count")])
    };
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(&native, &[json!("hello"), json!(3)], &mut scratch).unwrap();
    let cell = call.cells()[0];
    assert_eq!(cell % ALIGN as u64, 0);
    let numbers: Vec<(usize, u32)> = call.numbers().collect();
    assert_eq!(numbers, [(1, 3)], "only the script's own number");
    assert_eq!(header_u32(cell, ELEMENT_BYTES_AT), 1);
    // SAFETY: the object's kind word, in its header.
    let kind = unsafe { ((cell as usize + ELEMENT_KIND_AT) as *const u64).read_unaligned() };
    assert_eq!(kind, CHARACTER_KIND);
}

#[test]
fn several_objects_and_a_buffer_do_not_overlap_and_are_wiped() {
    let native = synthetic(&[
        ("ScriptString", "first"),
        ("int*", "filled"),
        ("ScriptString", "second"),
    ]);
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let first = text_of(100);
    let call = marshal(
        &native,
        &[json!(first), json!({"out": "int"}), json!("second")],
        &mut scratch,
    )
    .unwrap();
    let cells = call.cells().to_vec();
    let object_end = |cell: u64, len: usize| cell + (CHARACTERS_AT + len + 1) as u64;
    assert!(object_end(cells[0], first.len()) <= cells[1]);
    assert!(cells[1] < cells[2]);
    // SAFETY: the second object, alive with the call.
    assert_eq!(unsafe { read_as_handler(cells[2]) }.unwrap(), b"second");
    // From the first object to the end of the second, all of it the call's.
    let span = (object_end(cells[2], "second".len()) - cells[0]) as usize;
    drop(call);
    assert_eq!(scratch.used(), 0);
    // SAFETY: the scratch's memory, given back but still the arena's.
    let wiped = unsafe { std::slice::from_raw_parts(cells[0] as *const u8, span) };
    assert!(wiped.iter().all(|byte| *byte == 0));
}

#[test]
fn the_scratch_size_covers_the_longest_text_exactly() {
    let native = synthetic(&[("ScriptString", "text")]);
    let mut scratch = Scratch::heap(native.scratch_bytes());
    let call = marshal(&native, &[json!(text_of(MAX_TEXT))], &mut scratch).unwrap();
    assert_eq!(handler_reads(&call).len(), MAX_TEXT);
    drop(call);
    assert_eq!(scratch.peak(), native.scratch_bytes());
}

#[test]
fn left_off_the_end_it_is_the_empty_string_object() {
    let native = synthetic(&[("int", "count"), ("ScriptString", "text")]);
    let wire = prepare(&native, &[json!(1)]).unwrap();
    assert_eq!(wire[1], json!(""));
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(&native, &wire, &mut scratch).unwrap();
    let cell = call.cells()[1];
    assert_eq!(header_u32(cell, COUNT_AT), 0);
    assert_eq!(header_u32(cell, CAPACITY_AT), 1);
    // SAFETY: the object's NUL, right after its header.
    assert_eq!(
        unsafe { ((cell as usize + CHARACTERS_AT) as *const u8).read() },
        0
    );
}

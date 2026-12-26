// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::call::MAX_OUTS;
use super::prepare::guid;
use super::*;
use serde_json::{Value, json};

/// What `call` gives when the native filled its result cells with `cells`.
fn results_of(call: &mut Call, cells: [u64; RESULT_CELLS]) -> Vec<Value> {
    *call.buffers().2 = cells;
    call.results()
}

#[test]
fn a_script_s_arguments_are_checked_and_laid_out_as_the_game_expects() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    // (Entity, Vector3, BOOL, BOOL, BOOL, float): 2 + 2 + 3 + 1 cells.
    let native = table.find("SetEntityCoordsNoOffset").unwrap();
    let entity = "000000000000000A000000000000000B";
    let wire = prepare(
        native,
        &[
            json!(entity),
            json!(1.5),
            json!(-2),
            json!(3.25),
            json!(true),
            json!(0),
            json!(false),
            json!(1),
        ],
    )
    .unwrap();
    assert_eq!(
        wire,
        [
            json!(entity),
            json!({"x": 1.5, "y": -2.0, "z": 3.25}),
            json!(true),
            json!(false),
            json!(false),
            json!(1.0)
        ]
    );
    let mut call = marshal(native, &wire, &mut scratch).unwrap();
    assert_eq!(
        call.cells(),
        [
            0xB,
            0xA,
            u64::from(1.5f32.to_bits()) | (u64::from((-2.0f32).to_bits()) << 32),
            u64::from(3.25f32.to_bits()),
            1,
            0,
            0,
            u64::from(1.0f32.to_bits()),
        ]
    );
    assert_eq!(call.cells().len(), native.cells());
    // The handler gets every cell of the call, the unused ones zero, aligned for vectors.
    let (args, count, results) = call.buffers();
    assert_eq!(count, 8);
    assert!(args[8..].iter().all(|cell| *cell == 0));
    assert_eq!(args.as_ptr() as usize % 16, 0);
    assert_eq!(results.as_ptr() as usize % 16, 0);
    assert_eq!(call.numbers().count(), 0);
    drop(call);
    assert_eq!(scratch.used(), 0, "a call gives its memory back");
    // A vector may also be a table; an entity nil.
    let again = prepare(
        native,
        &[
            Value::Null,
            json!({"x": 1.5, "y": -2, "z": 3.25}),
            json!(true),
            json!(false),
            json!(false),
            json!(1),
        ],
    )
    .unwrap();
    assert_eq!(again[0], Value::Null);
    assert_eq!(again[1..], wire[1..]);

    // Mistakes are named where the script can see them.
    let error = prepare(native, &[wire.clone(), vec![json!(1)]].concat()).unwrap_err();
    assert!(error.contains("takes 6 arguments"), "{error}");
    // What is left off the end is zero.
    assert_eq!(
        prepare(native, &[json!(entity)]).unwrap()[1..],
        [
            json!({"x": 0.0, "y": 0.0, "z": 0.0}),
            json!(false),
            json!(false),
            json!(false),
            json!(0.0)
        ]
    );
    let error = prepare(native, &[json!(12), json!(1), json!(2), json!(3)]).unwrap_err();
    assert!(error.contains("argument 1 (`Entity entity`)"), "{error}");
    // The game trusts nothing the server sends either, and a refusal gives the memory back.
    assert!(marshal(native, &wire[..5], &mut scratch).is_err());
    let mut forged = wire.clone();
    forged[0] = json!(0x1234_5678u64);
    assert!(matches!(
        marshal(native, &forged, &mut scratch),
        Err(Failure::Refused(_))
    ));
    assert_eq!(scratch.used(), 0);
}

#[test]
fn a_script_s_numbers_are_32_bits_and_model_keys_64() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    // `int`: the bits above 32 are not sent, and the game cuts them again.
    let health = table.find("SET_ENTITY_HEALTH").unwrap();
    assert_eq!(
        health.parameters.iter().map(|p| p.kind).collect::<Vec<_>>(),
        [Kind::Guid, Kind::Int32, Kind::Guid, Kind::Bool, Kind::Bool]
    );
    let wire = prepare(health, &[Value::Null, json!(0x7FF6_0000_00C8u64)]).unwrap();
    assert_eq!(wire[1], json!(0xC8));
    let forged = [
        Value::Null,
        json!(0x7FF6_1234_5678u64),
        Value::Null,
        json!(false),
        json!(false),
    ];
    let call = marshal(health, &forged, &mut scratch).unwrap();
    assert_eq!(call.cells()[2], 0x1234_5678);
    // The health is read as a whole number (`crate::plain`).
    assert_eq!(call.numbers().count(), 0);
    drop(call);
    // A negative number keeps its 32 bits: -1 is 0xFFFFFFFF, not 64 bits of ones.
    assert_eq!(
        prepare(health, &[Value::Null, json!(-1)]).unwrap()[1],
        json!(0xFFFF_FFFFu32)
    );
    let mut minus = forged.clone();
    minus[1] = json!(-1);
    let call = marshal(health, &minus, &mut scratch).unwrap();
    assert_eq!(call.cells()[2], 0xFFFF_FFFF);
    drop(call);

    // `Any` and handles likewise; an `Any` string is ROME VI's pointer, not a number.
    let (any, first) = table
        .all()
        .iter()
        .filter(|n| n.refusal().is_none())
        .find_map(|n| {
            let pair = |two: &[Parameter]| two.iter().all(|p| p.written == "Any");
            Some((n, n.parameters.windows(2).position(pair)?))
        })
        .expect("a native with two `Any` in a row");
    // The cell the first of the two is in.
    let cell: usize = any.parameters[..first].iter().map(|p| p.kind.cells()).sum();
    let mut arguments = crate::index_limit_tests::plain_arguments(any);
    arguments[first..first + 2].clone_from_slice(&[json!("text"), json!(0x7FF6_09FF_FFFFu64)]);
    let call = marshal(any, &arguments, &mut scratch).unwrap();
    // SAFETY: the cell is the address of the call's own NUL-terminated copy.
    let text =
        unsafe { std::ffi::CStr::from_ptr(call.cells()[cell] as usize as *const std::ffi::c_char) };
    assert_eq!(text.to_bytes(), b"text");
    assert_eq!(call.cells()[cell + 1], 0x09FF_FFFF);
    // The two parameters' numbers (the plain arguments around them are numbers too).
    let pair_numbers = |call: &crate::Call<'_>| {
        call.numbers()
            .filter(|(index, _)| (first..first + 2).contains(index))
            .collect::<Vec<_>>()
    };
    assert_eq!(pair_numbers(&call), [(first + 1, 0x09FF_FFFF)]);
    drop(call);
    // A fraction in `Any` is a float's 32 bits, a number like any other.
    arguments[first..first + 2].clone_from_slice(&[json!(0.5), json!(1)]);
    let call = marshal(any, &arguments, &mut scratch).unwrap();
    assert_eq!(
        pair_numbers(&call),
        [(first, 0.5f32.to_bits()), (first + 1, 1)]
    );
    drop(call);
    let blip = table
        .all()
        .iter()
        .find(|n| n.parameters.len() == 1 && n.parameters[0].written == "Blip")
        .expect("a native of one blip");
    let call = marshal(blip, &[json!(u64::MAX)], &mut scratch).unwrap();
    assert_eq!(call.cells(), [0xFFFF_FFFF]);
    drop(call);

    // Model keys keep all 64 bits, and are not numbers to check.
    let model = table.find("REQUEST_MODEL").unwrap();
    assert_eq!(model.parameters[0].kind, Kind::Hash64);
    let key = 0x1234_5678_9ABC_DEF0u64;
    let wire = prepare(model, &[json!(key)]).unwrap();
    assert_eq!(wire, [json!(key as i64), json!(false)]);
    let call = marshal(model, &wire, &mut scratch).unwrap();
    assert_eq!(call.cells(), [key, 0]);
    assert_eq!(call.numbers().count(), 0);
    drop(call);
    // A model's name is its key, in both paths.
    let airbus = model_key("airbus");
    assert_eq!(airbus, 0xEEBA_E6AD_3830_E800);
    let wire = prepare(model, &[json!("airbus")]).unwrap();
    assert_eq!(wire, [json!(airbus as i64), json!(false)]);
    let call = marshal(model, &[json!("AIRBUS"), json!(false)], &mut scratch).unwrap();
    assert_eq!(call.cells(), [airbus, 0]);
    assert_eq!(call.numbers().count(), 0);
    drop(call);
    for nothing in [json!(""), json!(true), json!({"x": 1}), json!(1.5)] {
        assert!(
            prepare(model, std::slice::from_ref(&nothing)).is_err(),
            "{nothing}"
        );
        assert!(marshal(model, &[nothing, json!(false)], &mut scratch).is_err());
    }
    // A door's handle is never a name.
    let door = table.find("IS_DOOR_CLOSED").unwrap();
    assert!(!door.parameters[0].takes_model());
    assert!(prepare(door, &[json!("DOOR")]).is_err());
    assert!(marshal(door, &[json!("DOOR")], &mut scratch).is_err());
    assert_eq!(prepare(door, &[json!(key)]).unwrap(), [json!(key as i64)]);
    let keyed = table
        .all()
        .iter()
        .filter(|n| n.parameters.iter().any(|p| p.kind == Kind::Hash64))
        .count();
    // Every whole 64-bit cell the handlers read as a value (docs/design/NATIVES-TRACED.md):
    // model keys, doors' handles, outfit items and requests, texture dictionary keys, 64-bit
    // flag masks, packed location slots, packed kit entries, item keys, navmesh swap names,
    // interior types, packed argument blocks, the leave-vehicle option pair, the tag natives'
    // option bytes, crime ids (batch 52) and other 64-bit values.
    assert_eq!(keyed, 346);
    // GET_ENTITY_MODEL gives a key back whole, for the next native.
    let get = table.find("GET_ENTITY_MODEL").unwrap();
    let mut call = marshal(get, &[Value::Null], &mut scratch).unwrap();
    let mut cells = [0; RESULT_CELLS];
    cells[0] = key;
    assert_eq!(results_of(&mut call, cells), [json!(key as i64)]);
    drop(call);

    // Entity references stay 128 bits.
    let guid = "7FF6123456789ABC0000000000000001";
    let mut referenced = forged.clone();
    referenced[0] = json!(guid);
    let call = marshal(health, &referenced, &mut scratch).unwrap();
    assert_eq!(call.cells()[..2], [1, 0x7FF6_1234_5678_9ABC]);
}

#[test]
fn hashes_strings_and_pointers_never_carry_an_address() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let model = table
        .all()
        .iter()
        .find(|n| n.parameters.len() == 1 && n.parameters[0].kind == Kind::Hash)
        .unwrap();
    assert_eq!(
        prepare(model, &[json!("adder")]).unwrap(),
        [json!(0xB779_A091u32)]
    );
    assert_eq!(prepare(model, &[json!(7)]).unwrap(), [json!(7)]);

    let print = table.find("PRINTSTRING").unwrap();
    let wire = prepare(print, &[json!("hello")]).unwrap();
    let call = marshal(print, &wire, &mut scratch).unwrap();
    // The string is the call's own script string object, in its scratch.
    // SAFETY: the cell is the address of the call's own object, alive with the call.
    let text = unsafe { super::script_string::read_as_handler(call.cells()[0]) };
    assert_eq!(text.unwrap(), b"hello");
    drop(call);
    assert!(prepare(print, &[json!(0xDEAD_BEEFu64)]).is_err());
    assert!(marshal(print, &[json!(0xDEAD_BEEFu64)], &mut scratch).is_err());
    assert!(marshal(print, &[json!("a\0b")], &mut scratch).is_err());

    // A pointer parameter: a buffer of the game's own, never a number.
    let pointer = table
        .all()
        .iter()
        .find(|n| {
            n.parameters.len() == 2
                && n.parameters[0].kind == Kind::Guid
                && n.parameters[1].kind == Kind::Pointer(Pointee::Vector)
        })
        .expect("a native that fills a vector");
    let guid = json!("00000000000000010000000000000002");
    assert!(prepare(pointer, &[guid.clone(), json!(0x7FF0_0000_0000u64)]).is_err());
    assert!(
        marshal(
            pointer,
            &[guid.clone(), json!(0x7FF0_0000_0000u64)],
            &mut scratch
        )
        .is_err()
    );
    // Left out, or asked for by kind.
    let wire = prepare(pointer, std::slice::from_ref(&guid)).unwrap();
    assert_eq!(wire[1], Value::Null);
    let call = marshal(pointer, &wire, &mut scratch).unwrap();
    assert_eq!(
        call.cells()[2] % 16,
        0,
        "vector stores need 16-byte alignment"
    );
    assert_eq!(call.numbers().count(), 0);
    // SAFETY: the cell is the address of the call's own 64-cell buffer.
    unsafe {
        let cells = call.cells()[2] as *mut u64;
        *cells = u64::from(1.0f32.to_bits()) | (u64::from(2.0f32.to_bits()) << 32);
        *cells.add(1) = u64::from(3.0f32.to_bits());
    }
    // The buffer's value comes last, behind the native's own result.
    let filled = json!({"x": 1.0, "y": 2.0, "z": 3.0});
    assert_eq!(call.results().last(), Some(&filled));
    drop(call);
    // What one call was given, the next does not see.
    let wire = prepare(pointer, &[guid, json!({"out": 3})]).unwrap();
    let call = marshal(pointer, &wire, &mut scratch).unwrap();
    assert_eq!(call.results().last(), Some(&json!([0, 0, 0])));
    drop(call);
    assert!(prepare(pointer, &[json!(null), json!({"out": "window"})]).is_err());
}

#[test]
fn a_string_for_a_pointer_parameter_is_refused_on_both_ends() {
    // No pointer parameter is read as characters: a string's bytes would be read as the
    // buffer's fields, and a field the game follows as an address would be made of text.
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let mut pointers = 0;
    for native in table().all().iter().filter(|n| n.refusal().is_none()) {
        for (index, parameter) in native.parameters.iter().enumerate() {
            if !matches!(parameter.kind, Kind::Pointer(_)) {
                continue;
            }
            pointers += 1;
            let mut given: Vec<Value> = native
                .parameters
                .iter()
                .map(|p| match p.kind {
                    Kind::Text | Kind::ScriptString => json!(""),
                    Kind::Vector => json!({"x": 0.0, "y": 0.0, "z": 0.0}),
                    Kind::Guid | Kind::Pointer(_) => Value::Null,
                    Kind::Bool => json!(false),
                    _ => json!(0),
                })
                .collect();
            given[index] = json!("text");
            let refused = prepare(native, &given).expect_err(native.name);
            assert!(refused.contains("never a string"), "{refused}");
            let mut wire = prepare(native, &given[..index]).unwrap_or_default();
            if wire.len() != native.parameters.len() {
                continue;
            }
            wire[index] = json!("text");
            assert!(
                marshal(native, &wire, &mut scratch).is_err(),
                "{}: {}",
                native.name,
                parameter.name
            );
        }
    }
    assert!(pointers > 500, "{pointers} pointer parameters");
    assert_eq!(scratch.used(), 0);
}

#[test]
fn a_c_string_parameter_gets_the_characters_and_a_nul() {
    // `_TEXT_LABEL_TO_STRING` measures its cell with the C library's `strlen` and copies that
    // many bytes into a script string (image `+0x3E94D90`): plain characters, not an object.
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let label = table().find("_TEXT_LABEL_TO_STRING").unwrap();
    assert_eq!(label.parameters[0].kind, Kind::Text);
    let wire = prepare(label, &[json!("hello")]).unwrap();
    let call = marshal(label, &wire, &mut scratch).unwrap();
    // SAFETY: the cell is the address of the call's own NUL-terminated copy.
    let text =
        unsafe { std::ffi::CStr::from_ptr(call.cells()[0] as usize as *const std::ffi::c_char) };
    assert_eq!(text.to_bytes(), b"hello");
    assert!(
        call.numbers().all(|(index, _)| index != 0),
        "an address of the call's own"
    );
    drop(call);
    let longest = "x".repeat(MAX_TEXT);
    assert!(prepare(label, &[json!(longest)]).is_ok());
    let too_long = json!("x".repeat(MAX_TEXT + 1));
    assert!(prepare(label, std::slice::from_ref(&too_long)).is_err());
    assert!(marshal(label, &[too_long, json!(0)], &mut scratch).is_err());
    assert!(prepare(label, &[json!("a\0b")]).is_err());
    assert!(marshal(label, &[json!("a\0b"), json!(0)], &mut scratch).is_err());
    assert!(prepare(label, &[json!(0x7FF0_0000_0000u64)]).is_err());
    assert!(marshal(label, &[json!(0x7FF0_0000_0000u64), json!(0)], &mut scratch).is_err());
    assert_eq!(scratch.used(), 0);
}

#[test]
fn results_come_back_typed() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let mut cells = [0u64; RESULT_CELLS];
    cells[0] = u64::from(10.5f32.to_bits()) | (u64::from((-4.0f32).to_bits()) << 32);
    cells[1] = u64::from(71.25f32.to_bits());
    let coords = table.find("GET_ENTITY_COORDS").unwrap();
    let mut call = marshal(coords, &[json!(null), json!(true)], &mut scratch).unwrap();
    assert_eq!(
        results_of(&mut call, cells),
        [json!({"x": 10.5, "y": -4.0, "z": 71.25})]
    );
    drop(call);
    let exists = table.find("DOES_ENTITY_EXIST").unwrap();
    let mut call = marshal(exists, &[json!(null)], &mut scratch).unwrap();
    assert_eq!(results_of(&mut call, [1; RESULT_CELLS]), [json!(true)]);
    assert_eq!(results_of(&mut call, [0; RESULT_CELLS]), [json!(false)]);
    drop(call);
    // An entity comes back as 32 hex digits a script hands to the next native, or nil.
    let ped = table
        .all()
        .iter()
        .find(|n| n.result == Some(Kind::Guid) && n.parameters.is_empty())
        .unwrap();
    let mut call = marshal(ped, &[], &mut scratch).unwrap();
    let mut cells = [0u64; RESULT_CELLS];
    assert_eq!(results_of(&mut call, cells), [Value::Null]);
    (cells[0], cells[1]) = (0xB, 0xA);
    let results = results_of(&mut call, cells);
    assert_eq!(results, [json!("000000000000000A000000000000000B")]);
    assert_eq!(guid(&results[0]), Some((0xA << 64) | 0xB));
    drop(call);
    // No result for void; an int is 32 bits, signed.
    let void = table.find("SET_ENTITY_HEADING").unwrap();
    let mut call = marshal(void, &[json!(null), json!(90.0)], &mut scratch).unwrap();
    assert!(results_of(&mut call, cells).is_empty());
    drop(call);
    let int = table
        .all()
        .iter()
        .find(|n| n.result == Some(Kind::Int32) && n.parameters.is_empty())
        .unwrap();
    cells[0] = 0xFFFF_FFFF;
    let mut call = marshal(int, &[], &mut scratch).unwrap();
    assert_eq!(results_of(&mut call, cells), [json!(-1)]);
}

#[test]
fn only_natives_registered_under_a_name_run() {
    // Every native of the built-in table has a name now; a table with one that has none still
    // refuses it.
    assert!(table().all().iter().all(Native::named));
    let unnamed_table = super::table::Table::parse(
        "94CF96E6CE45C1FD\t4BF4810\tAUDIO\t_0x94CF96E6CE45C1FD\tunnamed\tint\t\t\t\t\n",
    )
    .unwrap();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let unnamed: Vec<&Native> = unnamed_table.all().iter().filter(|n| !n.named()).collect();
    assert_eq!(unnamed.len(), 1);
    for native in unnamed {
        let table = &unnamed_table;
        // By its hash, the only way to name it: refused by the server and by the game.
        let found = table.find(&format!("0x{:016X}", native.hash)).unwrap();
        let marshalled = marshal(found, &[], &mut scratch)
            .map(|_| Vec::new())
            .map_err(|e| e.to_string());
        for error in [prepare(found, &[]), marshalled] {
            let error = error.unwrap_err();
            assert!(
                error.contains("has no name") && error.contains("0x"),
                "{error}"
            );
        }
    }
    // A proposed name (`_NAME`) is a name, and a hash that maps to a named native is it.
    let table = table();
    let proposed = table
        .all()
        .iter()
        .find(|n| n.named() && n.name.starts_with('_') && n.parameters.is_empty() && !n.denied)
        .unwrap();
    assert!(proposed.named() && proposed.refusal().is_none());
    assert!(prepare(proposed, &[]).is_ok());
    let heading = table.find("SET_ENTITY_HEADING").unwrap();
    let by_hash = table.find(&format!("0x{:016X}", heading.hash)).unwrap();
    assert!(prepare(by_hash, &[Value::Null, json!(1.0)]).is_ok());
    // A hash nobody registered is no native at all.
    assert!(table.find("0x0000000000000001").is_none());
}

#[test]
fn an_outfit_item_reaches_the_game_with_all_64_bits() {
    // The item's key low, its state high: `base` (0x44E21C90) for most garments. Above 2^53,
    // where a float would round it; and one with the top bit set (a negative Lua integer).
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for item in [
        (0x44E2_1C90u64 << 32) | 0x1234_ABCD,
        (0x44E2_1C90u64 << 32) | 0xFFFF_FFFF,
        (0xC4E2_1C90u64 << 32) | 0x0000_0001,
    ] {
        assert!(item > 1 << 53);
        for name in [
            "_INSERT_OUTFIT_COLLECTION_ITEM",
            "_UPDATE_OUTFIT_COLLECTION_ITEM",
        ] {
            let native = table.find(name).unwrap();
            assert_eq!(
                native.signature(),
                format!("BOOL {name}(int collection, Hash64 item)")
            );
            let wire = prepare_exact(native, &[json!(3), json!(item as i64)]).unwrap();
            // As the server sends it to the game, and the game reads it.
            let sent = romevi_session::packet::ToClient::Native {
                id: 1,
                name: format!("0x{:016X}", native.hash),
                args: wire,
                resource: Some("wardrobe".into()),
            };
            let romevi_session::packet::ToClient::Native { args, .. } =
                romevi_session::packet::ToClient::decode(&sent.encode().unwrap()).unwrap()
            else {
                panic!("not a native");
            };
            let call = marshal(native, &args, &mut scratch).unwrap();
            assert_eq!(call.cells(), [3, item], "{name}");
            // Data, and the collection a whole number: neither is among the numbers checked.
            assert_eq!(call.numbers().count(), 0);
        }
        for (name, outfit_at, cells) in [
            ("_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED", 1, 5),
            (
                "_FORCE_APPLY_OUTFIT_AND_OVERRIDES_FROM_COLLECTION_TO_PED",
                1,
                7,
            ),
        ] {
            let native = table.find(name).unwrap();
            assert_eq!(native.parameters[outfit_at].name, "outfit");
            assert_eq!(native.parameters[outfit_at].kind, Kind::Hash64);
            assert_eq!(native.cells(), cells, "{name}");
            let given: Vec<Value> = native
                .parameters
                .iter()
                .map(|p| match p.kind {
                    Kind::Guid => Value::Null,
                    Kind::Hash64 => json!(item as i64),
                    _ => json!(0),
                })
                .collect();
            let wire = prepare_exact(native, &given).unwrap();
            let call = marshal(native, &wire, &mut scratch).unwrap();
            assert_eq!(call.cells()[1], item, "{name}");
        }
    }
    // An outfit request: 12 bytes by value, given back as two numbers and passed on as
    // two cells, never an address.
    let appearance = table.find("_GET_APPEARANCE_OF_OUTFIT_COLLECTION").unwrap();
    assert_eq!(
        (appearance.result, appearance.result_cells),
        (Some(Kind::Hash64), 2)
    );
    let mut call = marshal(appearance, &[json!(3)], &mut scratch).unwrap();
    let request = 0x8123_4567_89AB_CDEF_u64;
    let mut cells = [0; RESULT_CELLS];
    cells[..2].copy_from_slice(&[request, 0x55]);
    let given = results_of(&mut call, cells);
    drop(call);
    assert_eq!(given, [json!(request as i64), json!(0x55)]);
    // The argument's place, and its cell's (after a ped's two cells).
    for (name, at, cell) in [
        ("_HAS_OUTFIT_REQUEST_LOADED", 0, 0),
        ("_RELEASE_OUTFIT_REQUEST", 0, 0),
        ("_APPLY_INVENTORY_ITEM_TO_PED", 1, 2),
    ] {
        let native = table.find(name).unwrap();
        let mut args: Vec<Value> = native
            .parameters
            .iter()
            .map(|p| {
                if p.kind == Kind::Guid {
                    Value::Null
                } else {
                    json!(0)
                }
            })
            .collect();
        args[at] = given[0].clone();
        args[at + 1] = given[1].clone();
        let wire = prepare_exact(native, &args).unwrap();
        let call = marshal(native, &wire, &mut scratch).unwrap();
        assert_eq!(call.cells()[cell..cell + 2], [request, 0x55], "{name}");
        assert!(call.numbers().all(|(index, _)| index != at), "{name}");
    }
    // Not callable: its second argument is a script array.
    let conflicts = table
        .find("_REMOVE_CONFLICTING_OUTFIT_COLLECTION_ITEMS")
        .unwrap();
    assert!(conflicts.denied);
    assert!(
        prepare(conflicts, &[json!(3), json!(1)])
            .unwrap_err()
            .contains("is refused")
    );
}

#[test]
fn natives_that_crash_the_game_are_refused_on_both_ends() {
    let table = table();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let denied: Vec<&Native> = table.all().iter().filter(|n| n.denied).collect();
    assert!(!denied.is_empty());
    for native in denied {
        let args: Vec<Value> = native
            .parameters
            .iter()
            .map(|p| match p.kind {
                Kind::Text | Kind::ScriptString => json!("x"),
                _ => json!(1),
            })
            .collect();
        assert!(prepare(native, &args).unwrap_err().contains("refused"));
        assert!(marshal(native, &args, &mut scratch).is_err());
    }
}

#[test]
fn every_native_can_be_laid_out_with_plain_values() {
    // Whatever the table says a native takes, a call for it can be built: no type in the
    // table is left without a way to pass it.
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for native in table().all().iter().filter(|n| n.refusal().is_none()) {
        let given: Vec<Value> = native
            .parameters
            .iter()
            .enumerate()
            .map(|(index, p)| match p.kind {
                Kind::Int | Kind::Int32 | Kind::Hash | Kind::Hash64 => {
                    // 1, or the most the native takes when that is less.
                    let most = native
                        .limits()
                        .filter(|limit| limit.parameter == index)
                        .filter_map(|limit| limit.maximum);
                    json!(most.fold(1.0, f64::min) as i64)
                }
                Kind::Bool => json!(true),
                // 1.0: a time scale below normal speed is refused, and a dirt level above 1.0
                // (`LIMITS`).
                Kind::Float => json!(1.0),
                Kind::Guid => json!("00000000000000010000000000000002"),
                Kind::Vector => json!({"x": 1, "y": 2, "z": 3}),
                Kind::Text | Kind::ScriptString => json!("text"),
                Kind::Pointer(_) => {
                    match p.layout.as_ref().and_then(|layout| layout.class.as_ref()) {
                        // The script areas: a struct naming one of the classes they take.
                        Some(Class::Hashes(hashes)) => {
                            json!({"struct": {"size": 8, "class": hashes[0]}})
                        }
                        _ => Value::Null,
                    }
                }
            })
            .collect();
        let wire = prepare(native, &given).unwrap_or_else(|e| panic!("{e}"));
        let call = marshal(native, &wire, &mut scratch).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(call.cells().len(), native.cells(), "{}", native.name);
        let results = call.results();
        assert!(results.len() <= RESULT_CELLS + native.parameters.len());
    }
    assert_eq!(scratch.used(), 0);
}

#[test]
fn the_largest_call_any_native_allows_fits_the_scratch() {
    // Every string at 4096 bytes, every pointer a buffer: the scratch is never too small for a
    // call the checks let through (a string for a pointer is refused).
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let long = "x".repeat(MAX_TEXT);
    let mut largest = (0, "");
    for native in table().all().iter().filter(|n| n.refusal().is_none()) {
        assert!(native.cells() <= CALL_CELLS, "{}", native.name);
        let pointers = native
            .parameters
            .iter()
            .filter(|p| matches!(p.kind, Kind::Pointer(_)))
            .count();
        assert!(pointers <= MAX_OUTS, "{}", native.name);
        let bytes = native.scratch_bytes();
        assert!(bytes <= SCRATCH_BYTES, "{} needs {bytes}", native.name);
        largest = largest.max((bytes, native.name));
        // Strings wherever a string goes, then buffers wherever a pointer goes.
        for buffers in [false, true] {
            let given: Vec<Value> = native
                .parameters
                .iter()
                .map(|p| match p.kind {
                    Kind::Text | Kind::ScriptString => json!(long),
                    Kind::Pointer(_) if buffers => json!({"out": 32}),
                    Kind::Pointer(_) => Value::Null,
                    Kind::Int if p.written == "Any" => json!(long),
                    Kind::Guid | Kind::Vector => Value::Null,
                    _ => json!(0),
                })
                .collect();
            let Ok(wire) = prepare(native, &given) else {
                continue;
            };
            let call = marshal(native, &wire, &mut scratch).unwrap_or_else(|e| panic!("{e}"));
            drop(call);
        }
    }
    assert!(scratch.peak() <= largest.0 && largest.0 <= SCRATCH_BYTES);
    assert!(
        largest.0 > SCRATCH_BYTES / 2,
        "{largest:?}: the scratch is not oversized"
    );
}

/// Names, keys and name hashes the game itself holds (taken from its vehicle, ped and
/// archetype records): a model's key is not its [`joaat`].
pub(super) const MODELS: [(&str, u64, u32); 65] = [
    // Vehicles
    ("airbus", 0xEEBA_E6AD_3830_E800, 0x4C80_EB0E),
    ("apc", 0x3E44_C05A_19E2_EBBD, 0x2189_D250),
    ("bfinjection4", 0xE154_8070_616D_0EAA, 0x4454_6439),
    ("bogan", 0xF2AE_22B4_FF88_4488, 0xFF2C_D77B),
    ("caddy", 0x7859_CDC2_6928_CE2D, 0x4462_3884),
    ("coach", 0x49BC_B0CD_2D5C_EE43, 0x8471_8D34),
    ("crusher", 0x4750_05FA_8339_4E3E, 0x2089_8AFF),
    ("dominatorclassic", 0x5C47_1045_99AA_0B25, 0xE223_4987),
    ("emperor", 0x8DB3_B5E2_06EA_CA67, 0xD727_8283),
    ("freightgrain", 0x6478_4D26_585B_4C19, 0x264D_9262),
    ("greta", 0x1A57_DBC3_7E9F_7092, 0xEDB3_AEBD),
    ("inflatabletowring", 0xB65A_13C5_89DA_A389, 0xC2CF_E624),
    ("lazer", 0x6C00_88BE_0B14_40A1, 0xB39B_0AE6),
    ("mb210", 0x449A_8943_A9DA_8B26, 0x9C46_D824),
    ("neon", 0xE37C_F089_BDAF_E9F0, 0x91CA_96EE),
    ("phoenix", 0x7D40_9A35_DAD5_745B, 0x831A_21D5),
    ("reclaimer", 0x2C53_994D_504C_B073, 0x39DD_8BB8),
    ("sanchez", 0x10D3_23D5_55AC_74DB, 0x2EF8_9E46),
    ("sfb1000", 0x074C_429D_DE95_0BC5, 0x4E4E_FE36),
    ("squalo", 0x1894_B0C6_83E7_E218, 0x17DF_5EC2),
    ("tailgater2", 0x973E_6181_F0D8_79DD, 0xB5D3_06A4),
    ("TRAILERBAGGAGE2", 0x5206_C866_C9A1_2887, 0x64C2_DCAF),
    ("trailerlivestock", 0x590D_9A86_2B15_0F3B, 0xEA79_4BA2),
    ("trotter", 0x2559_BA9E_0E35_B891, 0x1159_8105),
    ("WALTON", 0xB74B_3DC9_EF39_491E, 0x62D8_48C4),
    // Peds
    (
        "cra_frog_bullamerican_m_00",
        0xE5AC_21F0_19D0_FEAB,
        0xC2D5_B90A,
    ),
    (
        "crm_dog_retrieverlabrador_m_00",
        0x9067_2F82_474E_460F,
        0x94E8_522F,
    ),
    ("ie_stick_m_00", 0x16B4_9839_3AD7_410C, 0x64F1_8951),
    (
        "s_m_x_mc_tacticalheavy_00",
        0xE3DC_5029_4544_F3DB,
        0x584D_ABFD,
    ),
    (
        "a_f_x_aa_newager_mixed_mixed_mid_00",
        0xDCF9_93D2_B91E_E19D,
        0x6E3D_29C9,
    ),
    ("cmp_junky_f_01", 0xA650_39ED_20DA_1F1F, 0x57D2_3706),
    ("csc_stu_stn06_f_00", 0x3B76_3EDC_1C2F_DA03, 0xEF2C_A305),
    ("m_air_hack_f_00", 0x6639_0F62_45F3_279D, 0x3666_25E7),
    (
        "s_f_x_aa_hankswafflesstaff_00",
        0xB761_C4BF_CFC3_0751,
        0xDF76_1497,
    ),
    (
        "s_f_y_aa_waitingstaffformal_00",
        0xD1C2_D92A_76D4_C40C,
        0xBF51_E8E4,
    ),
    (
        "a_m_x_aa_localgeneral_swim_mixed_mid_00",
        0xE5C4_6BAB_542B_B8BD,
        0x372A_61A9,
    ),
    (
        "a_m_y_kl_genpop_casual_mixed_mid_00",
        0xE4E4_0736_E366_D491,
        0x0361_9F78,
    ),
    ("cs_delights_bouncer", 0x96D9_2D9F_2D39_D637, 0x0DE7_4E83),
    ("cs_porn_actor", 0x9578_0EFD_73F0_E882, 0x489C_CD58),
    ("cti_pil_rd_sh_m_00", 0x8884_36B5_32DF_3DAB, 0x3D54_DCDD),
    ("ie_bshu_m_00", 0xBE0E_030E_C852_0E5B, 0x73D6_9D87),
    ("ie_vrpo_m_00", 0x0369_3786_7063_7E5E, 0x98AC_DD8E),
    (
        "s_m_x_aa_airlineattendant_00",
        0x12B5_F77F_AD7B_C664,
        0x83A0_E2B6,
    ),
    (
        "s_m_x_aa_privatesecurityhigh_00",
        0x416B_E529_F932_4D33,
        0x5145_207D,
    ),
    ("sws_misdr_m_00", 0x5107_33E7_2A25_6429, 0xE4B0_A179),
    // Objects
    ("s01_w16_055_hd", 0x0000_08B3_B209_0196, 0xC481_99AA),
    (
        "prop_am_barrier_rope_01c",
        0x0CEE_2D4B_BA4C_2556,
        0x28B6_633F,
    ),
    ("dn05_sho1b_screens", 0x19BE_7AE9_4498_7818, 0x8D2F_6390),
    ("s03_w17_010_lod", 0x265C_F8EC_BDFF_72AF, 0x043E_EC97),
    (
        "fh_lkv_06_manualterraincol_01",
        0x3309_7EE6_2381_232C,
        0xFB4C_0A5E,
    ),
    ("s08_w07_005_slod", 0x4023_09DF_9064_CDFC, 0x8F51_5D6A),
    (
        "fh_shl_02_am_e_water_scum_algae_gen_b_lod_cln",
        0x4D0A_8AFF_89B2_A62C,
        0xF2AC_C665,
    ),
    ("n03_w08_059_hd", 0x59DE_77E5_BBD6_EE6B, 0x326F_11BB),
    (
        "nb_tpk_04_pv_office_02_dtl",
        0x668A_CA70_7796_B286,
        0x4A7E_15BA,
    ),
    ("lo_dhl_01_bbd_03b", 0x7344_D142_F684_623A, 0xC9D0_1AF1),
    (
        "lo_int1_01_warehouse_02_lod",
        0x802A_A938_0A3A_5710,
        0x163F_1561,
    ),
    ("lo_dhl_road_2_15_lod", 0x8D09_FC41_A7E0_A419, 0x477D_30F8),
    ("s10_w06_021_hd", 0x99E0_089B_0E62_684F, 0xAE6D_37A5),
    ("tw7_29_building_04", 0xA693_6355_AF17_2048, 0xA777_AD7C),
    ("n09_w11_045_hd", 0xB366_7CBC_C881_190F, 0x5E20_45B8),
    ("n11_e01_064_lod", 0xC03A_4E9A_5877_1512, 0x4444_33C1),
    ("ss_16_fastfood", 0xCD25_A06B_D3BD_AF2F, 0x5C67_AFD4),
    ("s08_w10_002_hd", 0xD9D7_E4F8_BD63_8915, 0x8C61_F355),
    ("n10_w11_019_hd", 0xE697_3712_8585_3A07, 0x54F7_7426),
    ("cretacean_batchlod", 0xF362_7F29_570F_5FF6, 0x4749_804E),
];

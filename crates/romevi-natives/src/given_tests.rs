// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules of what a resource may give a native, each with a stand-in for the game.

use super::given::{Process, addressable, check, handles_in, object_in, suspicious};
use super::index_limit_tests::{named, plain_arguments};
use super::kinds::{Kind, Native};
use super::returned_objects::RETURNS_OBJECT;
use super::script_objects::NEEDS_SCRIPT_OBJECT;
use super::wide_numbers::WIDE_NUMBERS;
use super::{model_key, prepare, prepare_exact, table};
use serde_json::{Value, json};
use std::ops::Range;

/// The game's image, and a piece of its other memory.
const IMAGE: Range<u64> = 0x7FF6_1000_0000..0x7FF6_2000_0000;
const HEAP: Range<u64> = 0x0212_4000_0000..0x0213_4000_0000;
/// An object a native gave a resource.
const TOLD: Range<u64> = 0x0300_0000_0000..0x0300_0010_0000;

const GIVEN_OUT: u128 = (0x1234_5678_9ABC_DEF0 << 64) | 0x0212_5000_0000;

struct Game;

impl Process for Game {
    fn in_use(&self, address: u64) -> bool {
        [IMAGE, HEAP, TOLD]
            .iter()
            .any(|used| used.contains(&address))
    }
    fn in_game(&self, address: u64) -> bool {
        IMAGE.contains(&address) || TOLD.contains(&address)
    }
    fn gave(&self, handle: u128) -> bool {
        handle == GIVEN_OUT
    }
}

fn hex(handle: u128) -> Value {
    json!(format!("{handle:032X}"))
}

/// `native`'s plain arguments with `value` as the one at `index`.
fn with(native: &Native, index: usize, value: Value) -> Vec<Value> {
    let mut arguments = plain_arguments(native);
    arguments[index] = value;
    arguments
}

fn callable() -> impl Iterator<Item = &'static Native> {
    table()
        .all()
        .iter()
        .filter(|native| native.refusal().is_none())
}

#[test]
fn text_is_refused_where_the_table_does_not_say_text() {
    let mut seen = 0;
    for native in callable() {
        for (index, parameter) in native.parameters.iter().enumerate() {
            if parameter.kind != Kind::Int {
                continue;
            }
            seen += usize::from(parameter.written == "Any");
            let error = check(native, &with(native, index, json!("text")), &Game).unwrap_err();
            assert!(error.starts_with(native.name), "{error}");
            assert!(
                error.contains("it takes no text. Give it a number"),
                "{error}"
            );
        }
    }
    // The loop has to have met one.
    assert!(seen > 0, "no `Any` parameter");
    // A script hears it at once, on the server; the framework's own calls are written freely.
    let native = named("_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG");
    let given = [json!(7), json!(0), json!("250")];
    let error = prepare_exact(native, &given).unwrap_err();
    assert!(
        error.contains("argument 3") && error.contains("it takes no text"),
        "{error}"
    );
    assert!(prepare(native, &given).is_ok());
    assert!(prepare_exact(native, &[json!(7), json!(0), json!(250)]).is_ok());
    // Where the table says text, it goes through.
    let print = named("PRINTSTRING");
    assert_eq!(check(print, &[json!("hello")], &Game), Ok(()));
}

#[test]
fn a_key_the_game_cannot_have_is_refused_in_every_native() {
    for native in callable() {
        let numbers = WIDE_NUMBERS
            .iter()
            .find(|(name, _)| *name == native.name)
            .map_or(&[][..], |(_, indexes)| indexes);
        for (index, parameter) in native.parameters.iter().enumerate() {
            if parameter.kind != Kind::Hash64 {
                continue;
            }
            let asked =
                |value: u64| check(native, &with(native, index, json!(value as i64)), &Game);
            assert!(asked(IMAGE.start + 8).is_err(), "{}", native.name);
            assert!(asked(TOLD.start + 8).is_err(), "{}", native.name);
            // Numbers side by side may be anything else.
            let heap = asked(HEAP.start + 8);
            assert_eq!(
                heap.is_ok(),
                numbers.contains(&index),
                "{} {index}",
                native.name
            );
            for fine in [
                0,
                1,
                0xFFFF,
                u64::MAX,
                0xEEBA_E6AD_3830_E800,
                0x0400_0000_0000,
            ] {
                assert_eq!(asked(fine), Ok(()), "{} {fine:#x}", native.name);
            }
        }
    }
    let error = check(
        named("REQUEST_MODEL"),
        &[json!(HEAP.start), json!(false)],
        &Game,
    )
    .unwrap_err();
    assert_eq!(
        error,
        "REQUEST_MODEL: argument 1 (`Hash64 modelKey`): 0x21240000000 is no key of the game. Give \
         it the number a native returned or the reference lists; for a model, its name"
    );
}

#[test]
fn a_handle_is_taken_only_as_it_was_given_out() {
    let heading = named("SET_ENTITY_HEADING");
    let asked = |handle: u128| check(heading, &[hex(handle), json!(1.0)], &Game);
    let place = u128::from(HEAP.start + 0x40);
    for made_up in [place, place << 64, (5 << 64) | place, (place << 64) | 5] {
        let error = asked(made_up).unwrap_err();
        assert!(
            error.starts_with("SET_ENTITY_HEADING: argument 1 (`Entity entity`)")
                && error.contains("this handle is none the game gave"),
            "{error}"
        );
    }
    assert_eq!(asked(GIVEN_OUT), Ok(()));
    // The halves of one that was given out are not the handle.
    assert!(asked(GIVEN_OUT + (1 << 64)).is_err());
    // An ordinary handle needs no record: one from another resource or an earlier session.
    assert_eq!(asked(0x9F3A_11C2_7B5D_4E68_A1B2_C3D4_E5F6_0718), Ok(()));
    assert_eq!(check(heading, &[Value::Null, json!(1.0)], &Game), Ok(()));
    // The same where a native reads one through a pointer.
    let clip = named("SET_AMMO_IN_CLIP");
    let guid = |handle| [Value::Null, json!({ "guid": hex(handle) }), json!(12)];
    assert!(check(clip, &guid(place), &Game).is_err());
    assert_eq!(check(clip, &guid(GIVEN_OUT), &Game), Ok(()));
}

#[test]
fn a_struct_keeps_the_rules_however_it_is_put_together() {
    let native = named("_CREATE_SCRIPT_AREA");
    let asked = |set: Value| {
        let area = json!({"struct": {"size": 0x70, "class": 0xD6B1_6E1Eu32, "set": set}});
        check(native, &[json!(1), area, json!(0)], &Game)
    };
    let place = IMAGE.start + 0x1230;
    let (low, high) = (place as u32, (place >> 32) as u32);
    for set in [
        json!([[8, "int64", place]]),
        json!([[12, "int64", place]]),
        json!([[8, "int", low], [12, "int", high]]),
        json!([[8, "hash", low], [12, "hash", high]]),
        json!([[8, "entity", hex(u128::from(HEAP.start))]]),
    ] {
        let error = asked(set.clone()).unwrap_err();
        assert!(
            error.contains("argument 2") && error.contains("its field at"),
            "{error}"
        );
    }
    for set in [
        json!([[8, "vector3", {"x": 1.0, "y": 2.0, "z": 3.0}]]),
        json!([[8, "int", 500], [12, "int", 700]]),
        json!([[8, "int64", 1_760_000_000_000i64]]),
        json!([[8, "entity", hex(GIVEN_OUT)]]),
        json!([]),
    ] {
        assert_eq!(asked(set.clone()), Ok(()), "{set}");
    }
}

#[test]
fn a_native_that_needs_a_script_s_object_is_refused_by_two_lists() {
    assert!(NEEDS_SCRIPT_OBJECT.is_sorted_by_key(|(hash, _)| *hash));
    for (hash, name) in NEEDS_SCRIPT_OBJECT {
        let native = table().by_hash(*hash).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(native.name, *name);
        assert!(native.refusal().is_some(), "{name}: the table opens it");
        let error = check(native, &plain_arguments(native), &Game).unwrap_err();
        assert!(
            error.contains("only the game's own scripts have"),
            "{error}"
        );
    }
    // Nothing else that registers a callback or a listener with a buffer is callable.
    for native in callable() {
        let registers = ["REGISTER_", "ADD_"]
            .iter()
            .any(|verb| native.name.trim_start_matches('_').starts_with(verb))
            || native.name.contains("CREATE_");
        let listens = ["CALLBACK", "LISTENER", "EVENT_HANDLER"]
            .iter()
            .any(|what| native.name.contains(what));
        let buffer = native
            .parameters
            .iter()
            .any(|parameter| matches!(parameter.kind, Kind::Pointer(_)));
        assert!(!(registers && listens && buffer), "{}", native.name);
    }
}

#[test]
fn the_wide_numbers_are_parameters_of_the_table() {
    assert!(WIDE_NUMBERS.is_sorted_by_key(|(name, _)| *name));
    for (name, indexes) in WIDE_NUMBERS {
        let native = named(name);
        assert_eq!(native.name, *name, "an old name");
        for index in *indexes {
            assert_eq!(
                native.parameters[*index].kind,
                Kind::Hash64,
                "{name} {index}"
            );
        }
    }
}

/// The names of the parameters whose 64 bits are one random key.
const KEY_NAMES: &[&str] = &[
    "modelKey",
    "model",
    "modelHash",
    "originalModel",
    "newModel",
    "door",
    "textureDict",
    "textureName",
    "iplKey",
    "ipl",
    "txdKey",
    "name",
    "nameHash",
    "interiorType",
    "group",
];

/// Those that keep a key's rule under another name.
const OTHER_KEYS: &[&str] = &["value80", "activityValue", "key48", "callbackHandler"];

#[test]
fn every_64_bit_parameter_is_a_random_key_or_among_the_numbers() {
    for native in callable() {
        let numbers = WIDE_NUMBERS
            .iter()
            .find(|(name, _)| *name == native.name)
            .map_or(&[][..], |(_, indexes)| indexes);
        for (index, parameter) in native.parameters.iter().enumerate() {
            if parameter.kind == Kind::Hash64 {
                let strict =
                    KEY_NAMES.contains(&parameter.name) || OTHER_KEYS.contains(&parameter.name);
                assert_ne!(
                    strict,
                    numbers.contains(&index),
                    "{}.{}: a random key is named in KEY_NAMES, anything else is in WIDE_NUMBERS",
                    native.name,
                    parameter.name
                );
            }
        }
    }
}

#[test]
fn a_time_a_native_gave_is_taken_back_wherever_the_game_s_memory_is() {
    // Milliseconds since 1970 are a number like any other.
    const NOW: u64 = 0x01A2_A1D6_0288;
    struct Around;
    impl Process for Around {
        fn in_use(&self, address: u64) -> bool {
            address >> 30 == NOW >> 30
        }
        fn in_game(&self, address: u64) -> bool {
            object_in(named("_GET_POSIX_TIME_MS"), &[json!(NOW)]) == Some(address)
        }
        fn gave(&self, _: u128) -> bool {
            false
        }
    }
    let set = named("_COLLECTABLE_SET_TIME_FOUND");
    assert_eq!(check(set, &[json!(1), json!(NOW)], &Around), Ok(()));
}

#[test]
fn only_natives_that_give_objects_tell_a_place() {
    assert!(RETURNS_OBJECT.is_sorted());
    for name in RETURNS_OBJECT {
        assert_eq!(named(name).returns, "Any", "{name}");
    }
    let task = named("_REQUEST_MODEL_ASYNC");
    assert_eq!(object_in(task, &[json!(TOLD.start)]), Some(TOLD.start));
    for none in [json!(TOLD.start + 2), json!(5), Value::Null, hex(GIVEN_OUT)] {
        assert_eq!(object_in(task, &[none]), None);
    }
    let handles = [json!(5), hex(GIVEN_OUT), json!("_hello"), Value::Null];
    assert_eq!(handles_in(&handles).collect::<Vec<_>>(), [GIVEN_OUT]);
    assert!(suspicious(GIVEN_OUT, |half| Game.in_use(half)));
    assert!(!suspicious(7 << 64 | 9, |_| true));
}

/// An entity's handle as the game makes it: this process's id, then the time, a counter of ten
/// bits and the kind (2) above them.
#[test]
fn an_entity_s_handle_is_never_taken_for_another() {
    const PROCESS: u128 = 0x547A_BD40_B0A1_0C9E;
    const KIND: u128 = 2;
    for (time, counter) in [(0, 0), (0x6B20_95C6, 1), (u32::MAX, 0x3FF)] {
        let upper = KIND << 48 | counter << 32 | u128::from(time);
        assert!(!suspicious(upper << 64 | PROCESS, |_| true));
    }
}

/// The bits an address has, and those of the most memory a process of this game uses (64 GiB).
const ADDRESS_BITS: i32 = 47;
const MOST_MEMORY_BITS: i32 = 36;

#[test]
fn a_real_key_is_spread_over_all_64_bits() {
    // A wrong refusal comes once in 2^28 keys.
    const NAMES: u32 = 1 << 20;
    let expected = f64::from(NAMES) * 2f64.powi(ADDRESS_BITS - 64);
    let found = (0..NAMES)
        .filter(|name| addressable(model_key(&format!("prop_{name}"))))
        .count() as f64;
    assert!(
        (1.0..=3.0 * expected).contains(&found),
        "{found} of {expected} expected"
    );
}

/// Memory of the game's size in pieces of 1 GiB, each at a place of its own that `seed` picks.
struct Somewhere(std::collections::BTreeSet<u64>);

/// The bits of a piece's size.
const PIECE_BITS: i32 = 30;

impl Somewhere {
    fn new(seed: u32) -> Self {
        let place = |piece: u32| {
            model_key(&format!("{seed} {piece}")) & ((1 << (ADDRESS_BITS - PIECE_BITS)) - 1)
        };
        Self(
            (0..1 << (MOST_MEMORY_BITS - PIECE_BITS))
                .map(place)
                .collect(),
        )
    }
}

impl Process for Somewhere {
    fn in_use(&self, address: u64) -> bool {
        self.0.contains(&(address >> PIECE_BITS))
    }
    fn in_game(&self, address: u64) -> bool {
        IMAGE.contains(&address)
    }
    fn gave(&self, _: u128) -> bool {
        false
    }
}

/// With `ROMEVI_CALLS` a file of calls a server sent, one `{"name", "args"}` a line: none is
/// refused, wherever the game's memory is.
#[test]
#[ignore = "needs calls taken from a running server"]
fn no_call_a_server_sent_is_refused() {
    const PLACES: u32 = 200;
    let calls = std::fs::read_to_string(std::env::var("ROMEVI_CALLS").unwrap()).unwrap();
    let handle = |id: u64| Some(u128::from(id) << 32 | 0x9F3A_11C2_7B5D_4E68 << 64);
    let calls: Vec<(&Native, Vec<Value>)> = calls
        .lines()
        .map(|line| {
            let call: Value = serde_json::from_str(line).unwrap();
            let native = table().find(call["name"].as_str().unwrap()).unwrap();
            let mut args = call["args"].as_array().unwrap().clone();
            let shared = |id: romevi_session::entity::EntityId| handle(u64::from(id.get()));
            romevi_session::native_args::resolve_handles(&mut args, shared, handle).unwrap();
            let mut scratch = super::Scratch::heap(native.scratch_bytes());
            super::marshal(native, &args, &mut scratch).unwrap();
            (native, args)
        })
        .collect();
    for place in 0..PLACES {
        let game = Somewhere::new(place);
        for (native, args) in &calls {
            assert_eq!(check(native, args, &game), Ok(()));
        }
    }
    let names: std::collections::BTreeSet<_> =
        calls.iter().map(|(native, _)| native.name).collect();
    println!(
        "{} calls of {} natives, {PLACES} places of the memory: none refused",
        calls.len(),
        names.len()
    );
}

/// `cargo test -p romevi-natives --release -- --ignored --nocapture the_measure`, with
/// `ROMEVI_NAMES` a file of real names, one a line: how many of their keys can be addresses, and
/// what the rules cost a call.
#[test]
#[ignore = "a measurement"]
fn the_measure_of_real_names_and_of_the_cost() {
    if let Ok(path) = std::env::var("ROMEVI_NAMES") {
        let names = std::fs::read_to_string(path).unwrap();
        let mut keys: Vec<u64> = names.lines().map(|name| model_key(name.trim())).collect();
        keys.sort_unstable();
        keys.dedup();
        let can_be = keys.iter().filter(|key| addressable(**key)).count();
        println!(
            "{} keys, {can_be} can be an address; a wrong refusal of any of them in a session: {:.1e}",
            keys.len(),
            can_be as f64 * 2f64.powi(MOST_MEMORY_BITS - ADDRESS_BITS)
        );
    }
    let entity = hex(0x9F3A_11C2_7B5D_4E68_A1B2_C3D4_E5F6_0718);
    let walk = json!({"struct": {"size": 0x78, "set": [
        [8, "vector3", {"x": 1.0, "y": 2.0, "z": 3.0}], [0x18, "float", 1.0], [0x20, "int", -1]]}});
    const ROUNDS: u32 = 200_000;
    for (name, args) in [
        ("SET_ENTITY_HEADING", vec![entity.clone(), json!(90.0)]),
        (
            "REQUEST_MODEL",
            vec![json!(model_key("airbus") as i64), json!(false)],
        ),
        ("TASK_FOLLOW_NAV_MESH_TO_COORD", vec![entity, walk]),
    ] {
        let native = named(name);
        let start = std::time::Instant::now();
        for _ in 0..ROUNDS {
            check(native, std::hint::black_box(&args), &Game).unwrap();
        }
        println!("{name}: {:?} a call", start.elapsed() / ROUNDS);
    }
}

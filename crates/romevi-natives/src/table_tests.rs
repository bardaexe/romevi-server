// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::call_tests::MODELS;
use super::*;
use romevi_session::native_args::{
    ARG_ENTITY, ARG_HANDLE, ARG_PLAYER, resolve_arguments, resolve_entities, resolve_handles,
};
use serde_json::{Value, json};

#[test]
fn the_scripting_api_calls_a_native_by_its_domain_and_one_name() {
    let table = table();
    assert_eq!(table.domains().len(), 58);
    assert_eq!(domain_name("UIEVENTS"), "Uievents");
    assert_eq!(
        table.callable("Ped", "SET_PED_ARMOUR").unwrap().hash,
        0x3447_39AA_F8F2_9535
    );
    for (domain, name, expected) in [
        ("Ped", "SET_PED_ARMOR", "Did you mean SET_PED_ARMOUR?"),
        (
            "Ped",
            "GET_ENTITY_COORDS",
            "GET_ENTITY_COORDS is in Native.Entity",
        ),
        ("Ped", "SetPedArmour", "the native's name is SET_PED_ARMOUR"),
        ("Debug", "VI_CRASH_NOW_INT", "crashes the game"),
        (
            "PED",
            "SET_PED_ARMOUR",
            "Native has no PED. Did you mean Ped?",
        ),
        ("Pedd", "SET_PED_ARMOUR", "Did you mean Ped?"),
    ] {
        let error = table.callable(domain, name).unwrap_err();
        assert!(error.contains(expected), "{domain}.{name}: {error}");
    }
    // Every argument is given: the scripting API has no defaults.
    let armour = table.callable("Ped", "SET_PED_ARMOUR").unwrap();
    assert!(prepare(armour, &[json!(null)]).is_ok());
    assert!(
        prepare_exact(armour, &[json!(null)])
            .unwrap_err()
            .contains("takes 2")
    );
}

#[test]
fn a_player_is_their_ped_in_the_game_that_runs_the_call() {
    let armour = table().find("SET_PED_ARMOUR").unwrap();
    let mut wire = prepare_exact(armour, &[json!({ "player": 4 }), json!(50)]).unwrap();
    assert_eq!(wire[0], json!({ "player": 4 }));
    let ped = |player: u64| (player == 4).then_some(0xAB_u128);
    resolve_handles(&mut wire, |_| None, ped).unwrap();
    assert_eq!(wire[0], json!(format!("{:032X}", 0xAB)));
    let mut absent = prepare_exact(armour, &[json!({ "player": 5 }), json!(50)]).unwrap();
    assert_eq!(
        resolve_handles(&mut absent, |_| None, ped).unwrap_err(),
        "player 5 is not in this game"
    );
}

#[test]
fn api_objects_among_in_game_arguments_arrive_as_handles_or_nil() {
    let id = u64::from(romevi_session::entity::ENTITY_BASE) + 7;
    let mut args = vec![
        json!({ ARG_PLAYER: 4 }),
        json!({ "list": [{ ARG_ENTITY: id }, { ARG_PLAYER: 9 }], "n": 1 }),
        json!({ ARG_HANDLE: "000000000000000000000000000000CD" }),
    ];
    let local =
        |entity: romevi_session::entity::EntityId| (u64::from(entity.get()) == id).then_some(0xEF);
    let ped = |player: u64| (player == 4).then_some(0xAB_u128);
    resolve_arguments(&mut args, &local, &ped);
    assert_eq!(args[0], json!({ ARG_HANDLE: format!("{:032X}", 0xAB) }));
    assert_eq!(
        args[1],
        json!({ "list": [{ ARG_HANDLE: format!("{:032X}", 0xEF) }, null], "n": 1 })
    );
    assert_eq!(
        args[2],
        json!({ ARG_HANDLE: "000000000000000000000000000000CD" })
    );
}

#[test]
fn shared_entities_are_named_by_id_and_found_in_the_game() {
    let ghosted = table().find("_SET_ENTITY_GHOSTED").unwrap();
    let id = u64::from(romevi_session::entity::ENTITY_BASE) + 7;
    let wire = prepare(ghosted, &[json!(id), json!(true)]).unwrap();
    assert_eq!(wire[0], json!({ "entity": id }));
    // So is the form itself; a player's id is not an entity.
    assert_eq!(
        prepare(ghosted, &[json!({ "entity": id }), json!(true)]).unwrap(),
        wire
    );
    assert!(prepare(ghosted, &[json!(5), json!(true)]).is_err());
    // The game turns it into its own entity, or refuses the call.
    let mut args = wire.clone();
    resolve_entities(&mut args, |entity| {
        (u64::from(entity.get()) == id).then_some(0xA1)
    })
    .unwrap();
    assert_eq!(args[0], json!("000000000000000000000000000000A1"));
    let mut args = wire.clone();
    let error = resolve_entities(&mut args, |_| None).unwrap_err();
    assert!(error.contains("not in this game"), "{error}");
    // Untouched, the form never reaches a native.
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    assert!(marshal(ghosted, &wire, &mut scratch).is_err());
}

#[test]
fn the_table_holds_the_whole_build_and_finds_natives_by_any_spelling() {
    let table = table();
    assert_eq!(table.all().len(), 6829);
    let coords = table.find("GET_ENTITY_COORDS").unwrap();
    assert_eq!(
        (coords.hash, coords.offset),
        (0x6C66_0BB2_5792_A0F9, 0x3C0_9D00)
    );
    assert_eq!(
        coords.signature(),
        "Vector3 GET_ENTITY_COORDS(Entity entity, BOOL alive)"
    );
    assert_eq!(coords.cells(), 3);
    for spelling in [
        "GetEntityCoords",
        "ENTITY::GET_ENTITY_COORDS",
        "0x6C660BB25792A0F9",
        "_0x6c660bb25792a0f9",
        "get_entity_coords",
    ] {
        assert_eq!(
            table.find(spelling).unwrap().hash,
            coords.hash,
            "{spelling}"
        );
    }
    assert!(table.find("NO_SUCH_NATIVE").is_none());
    assert!(table.find("0x1").is_none());
    // Aliases reach the same native; every handler is inside the image and distinct.
    let aliased = table.all().iter().find(|n| !n.aliases.is_empty()).unwrap();
    assert_eq!(table.find(aliased.aliases[0]).unwrap().hash, aliased.hash);
    let mut offsets: Vec<u64> = table.all().iter().map(|n| n.offset).collect();
    offsets.sort_unstable();
    offsets.dedup();
    assert_eq!(offsets.len(), table.all().len());
    assert!(offsets.iter().all(|offset| *offset < 0x0ABB_6921));
}

#[test]
fn names_hash_as_the_game_hashes_them() {
    assert_eq!(joaat("adder"), 0xB779_A091);
    assert_eq!(joaat("ADDER"), joaat("adder"));
    assert_eq!(joaat(""), 0);
}

#[test]
fn model_keys_are_the_games_own() {
    for (name, key, hash) in MODELS {
        assert_eq!(model_key(name), key, "{name}");
        assert_eq!(model_key(&name.to_uppercase()), key, "{name}, upper case");
        assert_eq!(joaat(name), hash, "{name}");
        assert_ne!(u64::from(hash), key, "{name}");
        assert_eq!(model(&json!(name)), Some(key));
        assert_eq!(model(&json!(key)), Some(key));
        assert_eq!(model(&json!(key as i64)), Some(key));
    }
    // Every tail length, and more than one block.
    let lengths: std::collections::BTreeSet<usize> =
        MODELS.iter().map(|(name, ..)| name.len() % 16).collect();
    assert!(lengths.len() >= 12, "{lengths:?}");
    assert!(MODELS.iter().any(|(name, ..)| name.len() > 32));
}

#[test]
fn only_model_keys_take_names() {
    // A `Hash64` is any whole 64-bit cell the game reads as a value; only a model key (the
    // cell the game hands to its model lookup, named `modelKey`) also takes a model's name.
    let table = table();
    let mut models = 0;
    for native in table.all() {
        for parameter in &native.parameters {
            if parameter.name == "modelKey" {
                assert_eq!(
                    parameter.kind,
                    Kind::Hash64,
                    "{}: a 32-bit model key",
                    native.name
                );
            }
            models += usize::from(parameter.takes_model());
        }
    }
    assert_eq!(models, 62);
}

/// The natives whose handlers read a text argument as the game's script string object: every
/// table handler that tests the object's out-of-line flag and takes its characters (found
/// mechanically in build 1.0.2.1, docs/design/NATIVES-TRACED.md, "The script string object").
const SCRIPT_STRING_NATIVES: [u64; 30] = [
    0x5B0F_1F5A_271C_2DD5, // PRINTSTRING
    0x05F3_3D59_1702_14EA, // _STRING_TO_TEXT_LABEL (`+0x3E94F90` reads `text` as one)
    0x2F37_9AA0_F02C_1306, // VI_CRASH_NOW_STRING
    0xAA05_BD7B_CC3E_29C1, // _PRINT_LINE
    0xD6BD_37C2_7B33_065E, // GET_MATCHING_ENTITIES
    0xF264_E6DA_6193_AEFB, // _GET_MATCHING_ENTITIES_IN_SCRIPT_AREA
    0xFBAF_C777_947C_9E81, // START_SCRIPT_FIRE
    0x33BA_C61B_8087_328A, // _BUSYSPINNER_SET_TEXT
    0x36D4_0BF6_D8EA_1B16, // GET_HASH_KEY
    0x80C6_E1F1_84E0_E32E, // GET_LENGTH_OF_LITERAL_STRING
    0xE6F5_EF35_5D60_987E, // _GET_ARBITRARY_STRING_HASH
    0x953E_3D74_5EBD_5F97, // _GET_DYNAMIC_HASH_STRING
    0xB328_8879_94A5_0698, // _GET_LEGACY_STRING_HASH
    0x1738_B5FC_246D_29A8, // _GET_LEGACY_STRING_ID
    0xB89B_D731_9094_ADD8, // _GET_NONFINAL_HASH_FROM_STRING
    0x57DD_E4CA_5330_8CAD, // _GET_SCRIPT_CLASS_NAME_HASH_KEY
    0x355B_7C1A_FF13_C265, // _GET_SCRIPT_ENUM_VALUE_NAME_HASH_KEY
    0x7182_4647_B793_C743, // _GET_SCRIPT_EVENT_NAME_HASH_KEY
    0xC301_F025_1E3B_2F53, // _GET_SCRIPT_FIELD_NAME_HASH_KEY
    0xD37E_FD1F_F61F_C00A, // _GET_SCRIPT_HASH_KEY_64
    0x32B7_558E_D047_F5E5, // _GET_SCRIPT_METHOD_NAME_HASH_KEY
    0x7E79_4609_14D3_E425, // _GET_STAT_HASH_KEY
    0x3B78_6C0D_6288_906E, // _GET_TYPED_HASH_KEY_2
    0x7BE9_5D5F_B085_6A94, // _GET_TYPED_HASH_KEY_7
    0x79CC_E227_5741_E1B9, // _GET_TYPED_HASH_KEY_8
    0x29E1_A3B3_5F02_DE41, // NETWORK_HANDLE_FROM_MEMBER_ID
    0x16F6_73F7_EF8D_8444, // NETWORK_HANDLE_FROM_STRING
    0x0785_13A3_232A_E227, // NETWORK_HANDLE_FROM_USER_ID
    0xACE5_84FD_4713_29E0, // TASK_GO_TO_COORD_ANY_MEANS_EXTRA_PARAMS_WITH_CRUISE_SPEED
    0xD310_2DEA_56E8_1C60, // _TASK_START_SCENARIO_IN_PLACE_2
];

/// The natives whose handler reads a cell as plain characters up to a NUL (`const char*`):
/// the cell goes to the C library's `strlen` (docs/design/NATIVES-TRACED.md, batch 51).
const C_STRING_NATIVES: [u64; 1] = [
    0x1DB1_E7D1_420C_2FDB, // _TEXT_LABEL_TO_STRING
];

#[test]
fn text_parameters_are_the_script_strings_their_handlers_read() {
    let table = table();
    let mut marked: Vec<u64> = Vec::new();
    for native in table.all() {
        let strings = native
            .parameters
            .iter()
            .filter(|p| p.kind == Kind::ScriptString)
            .count();
        if strings > 0 {
            assert_eq!(strings, 1, "{}: one script string", native.name);
            marked.push(native.hash);
        }
        for parameter in &native.parameters {
            assert!(
                parameter.written != "const char*" || C_STRING_NATIVES.contains(&native.hash),
                "{} {}: read the handler first: a text parameter of this build is a \
                 ScriptString unless its handler takes characters \
                 (docs/design/NATIVES-TRACED.md)",
                native.name,
                parameter.name
            );
        }
    }
    marked.sort_unstable();
    let mut expected = SCRIPT_STRING_NATIVES.to_vec();
    expected.sort_unstable();
    assert_eq!(marked, expected);
    for hash in C_STRING_NATIVES {
        let native = table.by_hash(hash).unwrap();
        let plain = native.parameters.iter().filter(|p| p.kind == Kind::Text);
        assert_eq!(plain.count(), 1, "{}: one C string", native.name);
    }
    let crash = table.find("VI_CRASH_NOW_STRING").unwrap();
    assert!(
        crash.denied,
        "a script string never makes a crashing native callable"
    );
}

/// The arguments of a call in an example, from just after its `(`: each a literal as JSON,
/// or `None` for an expression (a variable, a call).
fn example_arguments(text: &str) -> Vec<Option<Value>> {
    let mut parts = vec![String::new()];
    let (mut depth, mut quote) = (0, None);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(c),
            (None, '-') if chars.peek() == Some(&'-') => {
                // A comment: `--[[ ... ]]`.
                let rest: String = chars.by_ref().take_while(|c| *c != ']').collect();
                assert!(rest.starts_with("-[["), "{text}");
                chars.next();
                continue;
            }
            (None, '(' | '{') => depth += 1,
            (None, ')') if depth == 0 => break,
            (None, ')' | '}') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut().unwrap().push(c);
    }
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| {
            if let Some(text) = part.strip_prefix('\'').and_then(|p| p.strip_suffix('\'')) {
                return Some(json!(text));
            }
            match part {
                "true" => return Some(json!(true)),
                "false" => return Some(json!(false)),
                "nil" => return Some(Value::Null),
                _ => {}
            }
            if let Some(fields) = part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) {
                let mut vector = serde_json::Map::new();
                for field in fields.split(',') {
                    let (name, value) = field.split_once('=')?;
                    vector.insert(name.trim().into(), json!(value.trim().parse::<f64>().ok()?));
                }
                return Some(Value::Object(vector));
            }
            if let Some(hex) = part.strip_prefix("0x") {
                return u64::from_str_radix(hex, 16).ok().map(|n| json!(n));
            }
            part.parse::<i64>()
                .map(|n| json!(n))
                .ok()
                .or_else(|| part.parse::<f64>().ok().map(|n| json!(n)))
        })
        .collect()
}

/// The natives' examples (`data/natives/examples/*.toml`), each file's text in one string.
fn native_examples() -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/natives/examples");
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "toml"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|path| std::fs::read_to_string(path).unwrap().replace("\r\n", "\n"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every call an example makes of a native with a 64-bit key, `<Domain>.X(...)` (in an
/// in-game function, or through `player.Native` on the server), passes the argument check,
/// with what it gives literally (an expression stands for a value the parameter takes). Each
/// written example of such a native calls it.
#[test]
fn examples_of_natives_with_64_bit_keys_pass_the_argument_check() {
    let examples = native_examples();
    let mut checked = 0;
    let mut written = 0;
    for native in table().all() {
        if !native.parameters.iter().any(|p| p.kind == Kind::Hash64) {
            continue;
        }
        // Its example, unless it is still `todo = true` (title only).
        let header = format!("[[\"ref:native/{}\"]]", native.name);
        if let Some(at) = examples.find(&header) {
            let entry = &examples[at + header.len()..];
            let entry = &entry[..entry.find("\n[[").unwrap_or(entry.len())];
            if !entry.contains("\ntodo = true") {
                written += 1;
            }
        }
        let called = format!(".{}(", native.name);
        let mut calls = Vec::new();
        for (at, _) in examples.match_indices(&called) {
            calls.push(&examples[at + called.len()..]);
        }
        for call in calls {
            let given = example_arguments(call);
            let mut args = Vec::new();
            let mut given = given.into_iter().peekable();
            for parameter in &native.parameters {
                let Some(value) = given.next() else { break };
                if parameter.kind == Kind::Vector && matches!(value, Some(Value::Number(_))) {
                    args.push(value.unwrap());
                    args.extend(given.next().flatten());
                    args.extend(given.next().flatten());
                    continue;
                }
                args.push(value.unwrap_or_else(|| match parameter.kind {
                    Kind::Bool => json!(false),
                    Kind::Float => json!(0.0),
                    Kind::Vector => json!({"x": 0.0, "y": 0.0, "z": 0.0}),
                    Kind::Text | Kind::ScriptString => json!(""),
                    Kind::Guid | Kind::Pointer(_) => Value::Null,
                    _ => json!(1),
                }));
            }
            let line = call.lines().next().unwrap_or_default();
            prepare(native, &args).unwrap_or_else(|why| panic!("{}({line}: {why}", native.name));
            checked += 1;
        }
    }
    assert!(checked >= written, "{checked} calls in {written} examples");
}

/// A domain as its fields: the name, the namespace and its natives' places in the table.
fn domain_fields(domain: &Domain) -> (&str, &str, &[usize]) {
    (&domain.name, domain.namespace, &domain.natives)
}

/// The table [`load`] parsed (at attach, in the game) is the table a fresh parse of the same
/// file gives, in every index.
#[test]
fn the_loaded_table_equals_a_fresh_parse() {
    load();
    let loaded = table();
    let fresh = table::Table::parse(table::SOURCE).unwrap();
    assert_eq!(loaded.natives, fresh.natives);
    assert_eq!(loaded.by_hash, fresh.by_hash);
    assert_eq!(loaded.by_name, fresh.by_name);
    assert_eq!(loaded.by_exact, fresh.by_exact);
    assert!(
        loaded
            .domains
            .iter()
            .map(domain_fields)
            .eq(fresh.domains.iter().map(domain_fields))
    );
    assert!(!loaded.natives.is_empty());
}

/// After [`load`] (the client's attach step, here on its own thread as there), what the first
/// frame does with the table (find a native, look one up by hash, list a domain) only reads it:
/// the table is parsed once, never again.
#[test]
fn after_the_attach_step_the_first_frame_only_reads_the_table() {
    std::thread::spawn(load).join().unwrap();
    let parsed = || table::PARSES.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(parsed(), 1);
    let native = table().find("PLAYER_PED_ID").unwrap();
    assert_eq!(table().by_hash(native.hash), Some(native));
    assert!(table().domain("Ped").is_some());
    load();
    assert_eq!(parsed(), 1);
}

#[test]
fn every_traced_confidence_word_is_judged_for_the_memory_check() {
    // A row whose handler was read takes its `int`s as plain numbers, not checked against
    // memory: a new `traced…` word must be added to that list on purpose, or not.
    for native in table().all() {
        if native.confidence.starts_with("traced") {
            assert!(
                super::kinds::CELLS_READ.contains(&native.confidence),
                "{}: {}",
                native.name,
                native.confidence
            );
        }
    }
}

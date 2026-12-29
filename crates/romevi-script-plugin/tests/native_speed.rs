// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a native call of an in-game function costs from the script to the game's side and back, and
//! what a frame costs in which nothing is due: a report, never an assertion. The game is a stand-in
//! that takes the call, checks it, lays it out as the game's side does and gives a made-up result, so
//! the figures are of our code alone. Run it on a release build:
//! `cargo test --release -p romevi-script-plugin --test native_speed -- --ignored --nocapture`.

use romevi_script_plugin::{
    romevi_script_create, romevi_script_destroy, romevi_script_read, romevi_script_request,
};
use romevi_session::packet::Function;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::time::{Duration, Instant};

/// How often each case is timed; the best is reported.
const ROUNDS: usize = 9;
/// The calls one frame makes, within a run's instructions and the frame's 2 ms.
const CALLS: u32 = 50;
/// The frames of one round.
const FRAMES: u64 = 400;
/// The resources of the frame in which nothing is due, and the waiting runs of each.
const RESOURCES: usize = 30;
const WAITING_RUNS: u64 = 4;

thread_local! {
    /// The memory the calls are laid out in, kept as the game keeps its own.
    static SCRATCH: RefCell<romevi_natives::Scratch> =
        RefCell::new(romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES));
}

/// What the game would give back: a value of the kind the native returns.
fn made_up(native: &romevi_natives::Native) -> Vec<Value> {
    match native.returns {
        "void" => Vec::new(),
        "Vector3" => vec![json!({"x": 10.5, "y": 20.25, "z": 30.125})],
        "Ped" => vec![json!("000000000000000000000000000000A1")],
        "BOOL" => vec![json!(true)],
        _ => vec![json!(123_456)],
    }
}

/// The game's side of the bridge, as `romevi-client` answers it.
unsafe extern "C" fn game(
    _: u32,
    hash: u64,
    input: *const u8,
    length: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    #[derive(serde::Deserialize)]
    struct Named {
        resource: String,
        args: Vec<Value>,
    }
    // SAFETY: the runtime passes live, disjoint buffers of these lengths.
    let (input, output) = unsafe {
        (
            std::slice::from_raw_parts(input, length),
            std::slice::from_raw_parts_mut(output, capacity),
        )
    };
    let named: Named = serde_json::from_slice(input).unwrap();
    romevi_session::resource::check_name(&named.resource).unwrap();
    let native = romevi_natives::table().by_hash(hash).unwrap();
    SCRATCH.with_borrow_mut(|scratch| {
        drop(romevi_natives::marshal(native, &named.args, scratch).unwrap());
    });
    let reply = serde_json::to_vec(&Value::Array(made_up(native))).unwrap();
    output[..reply.len()].copy_from_slice(&reply);
    reply.len() as isize
}

/// Send `request` and read its reply as the host does.
fn submit(handle: u64, request: &str) -> Value {
    // SAFETY: the text lives for the call.
    let status = unsafe { romevi_script_request(handle, request.as_ptr(), request.len()) };
    assert_eq!(status, 0);
    // SAFETY: a null buffer only asks the length.
    let length = unsafe { romevi_script_read(handle, std::ptr::null_mut(), 0) };
    let mut reply = vec![0u8; length];
    // SAFETY: `reply` has `length` writable bytes of its own.
    unsafe { romevi_script_read(handle, reply.as_mut_ptr(), reply.len()) };
    serde_json::from_slice(&reply).unwrap()
}

fn quiet(output: &Value) {
    let empty = json!([]);
    assert_eq!(output["errors"], empty, "{output}");
    assert_eq!(output["packets"], empty, "{output}");
}

/// Define `source` for `resource` and start `runs` runs of it.
fn start(handle: u64, resource: &str, source: &str, runs: u64) {
    let file = format!("{resource}/server.lua");
    let function = Function {
        hash: Function::hash_of(&file, 1, source),
        source: source.into(),
        file,
        line: 1,
        names: Vec::new(),
    };
    let define = json!({"op": "define", "resource": resource, "function": function,
        "compatible": false});
    quiet(&submit(handle, &define.to_string()));
    for task in 1..=runs {
        let run = json!({"op": "run", "resource": resource, "task": task,
            "function": function.hash, "args": []});
        quiet(&submit(handle, &run.to_string()));
    }
}

/// The best time of a round of [`FRAMES`] frames.
fn frames(handle: u64) -> Duration {
    let mut now = 0;
    let mut best = Duration::MAX;
    for _ in 0..=ROUNDS {
        let began = Instant::now();
        for _ in 0..FRAMES {
            now += 1;
            let frame = json!({"op": "frame", "milliseconds": now, "keys": {}});
            quiet(&submit(handle, &frame.to_string()));
        }
        best = best.min(began.elapsed());
    }
    best
}

#[test]
#[ignore = "a report to run by hand on a release build"]
fn native_speed_report() {
    romevi_natives::load();
    let loops = |before: &str, call: &str| {
        format!(
            "function()\n {before}\n while true do\n for i = 1, {CALLS} do {call} end\n \
             Thread.Wait(0)\n end\nend"
        )
    };
    let timed = |source: &str| {
        let handle = romevi_script_create(Some(game));
        start(handle, "hud", source, 1);
        let best = frames(handle);
        romevi_script_destroy(handle);
        best
    };
    let nothing = timed(&loops("", ""));
    for (name, before, call) in [
        ("no argument, a number", "", "Native.Misc.GET_GAME_TIMER()"),
        (
            "no argument, an entity",
            "",
            "Native.Player.PLAYER_PED_ID()",
        ),
        (
            "an entity and a switch, a vector",
            "local ped = Native.Player.PLAYER_PED_ID()",
            "Native.Entity.GET_ENTITY_COORDS(ped, true)",
        ),
        (
            "an entity and a number, nothing",
            "local ped = Native.Player.PLAYER_PED_ID()",
            "Native.Entity.SET_ENTITY_HEADING(ped, 1.5)",
        ),
        (
            "an entity and three switches, a switch",
            "local ped = Native.Player.PLAYER_PED_ID()",
            "Native.Ped.IS_PED_IN_ANY_VEHICLE(ped, false, false, false)",
        ),
    ] {
        let took = timed(&loops(before, call)).saturating_sub(nothing);
        let each = took.as_secs_f64() * 1e6 / (FRAMES as f64 * f64::from(CALLS));
        println!("{name:<40} {each:>8.2} us a call");
    }
    let handle = romevi_script_create(Some(game));
    for index in 0..RESOURCES {
        let source = "function() while true do Thread.Wait(100000000) end end";
        start(handle, &format!("idle{index}"), source, WAITING_RUNS);
    }
    let each = frames(handle).as_secs_f64() * 1e6 / FRAMES as f64;
    romevi_script_destroy(handle);
    println!(
        "{:<40} {each:>8.2} us a frame",
        "nothing due, 30 resources x 4 runs"
    );
}

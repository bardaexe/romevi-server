// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::packet::Function;

/// Send `text` as a request, then read its whole reply as the host does: the status and the
/// reply.
fn submit(handle: u64, text: &str) -> (i32, serde_json::Value) {
    // SAFETY: the text lives for the call.
    let status = unsafe { romevi_script_request(handle, text.as_ptr(), text.len()) };
    // SAFETY: a null buffer only asks the length.
    let length = unsafe { romevi_script_read(handle, std::ptr::null_mut(), 0) };
    let mut reply = vec![0u8; length];
    // SAFETY: `reply` has `length` writable bytes of its own.
    let read = unsafe { romevi_script_read(handle, reply.as_mut_ptr(), reply.len()) };
    assert_eq!(read, length);
    (status, serde_json::from_slice(&reply).unwrap())
}

/// A game that answers natives through the bridge, as `romevi-client` does: operation 1 with
/// the native's hash, the resource and the checked arguments in, the results (or why not) out.
unsafe extern "C" fn game(
    operation: u32,
    hash: u64,
    input: *const u8,
    length: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    // SAFETY: the runtime passes live, disjoint buffers of these lengths.
    let (input, output) = unsafe {
        (
            std::slice::from_raw_parts(input, length),
            std::slice::from_raw_parts_mut(output, capacity),
        )
    };
    if operation != 1 {
        return -1;
    }
    let input: serde_json::Value = serde_json::from_slice(input).unwrap();
    let resource = input["resource"].as_str().unwrap();
    assert_eq!(resource, "hud");
    let table = romevi_natives::table();
    let reply = match table.by_hash(hash).map(|native| native.name) {
        Some("PLAYER_PED_ID") => r#"["000000000000000000000000000000A1"]"#.to_owned(),
        // Coordinates of the entity it was asked about, so the test sees the argument arrive.
        Some("GET_ENTITY_COORDS") => {
            assert_eq!(input["args"][0], "000000000000000000000000000000A1");
            r#"[{"x":10.0,"y":20.0,"z":30.0}]"#.to_owned()
        }
        // The game's reason, which names the native and the resource.
        Some(name) => {
            serde_json::json!({"error": format!("{name}: refused for {resource}")}).to_string()
        }
        None => return -1,
    };
    output[..reply.len()].copy_from_slice(reply.as_bytes());
    reply.len() as isize
}

#[test]
fn an_in_game_function_runs_through_the_abi_and_answers_for_the_server() {
    let handle = romevi_script_create(Some(game));
    let source = "function(offset)\n  local ped = Native.Player.PLAYER_PED_ID()\n  Nui.Send({ shown = true })\n  Thread.Wait(0)\n  return Native.Entity.GET_ENTITY_COORDS(ped, true).z + offset\nend";
    let function = Function {
        hash: Function::hash_of("hud/server.lua", 4, source),
        source: source.into(),
        file: "hud/server.lua".into(),
        line: 4,
        names: vec!["Where".into()],
    };
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function,
        "compatible": false});
    assert_eq!(submit(handle, &define.to_string()).0, 0);
    let run = serde_json::json!({"op": "run", "resource": "hud", "task": 7,
        "function": function.hash, "args": [0.5]});
    assert_eq!(submit(handle, &run.to_string()).0, 0);
    let frame = |milliseconds: u64| {
        serde_json::json!({"op": "frame", "milliseconds": milliseconds, "keys": {}}).to_string()
    };
    let (_, output) = submit(handle, &frame(16));
    assert_eq!(
        output["pages"],
        serde_json::json!([{"t": "message", "resource": "hud", "data": {"shown": true}}])
    );
    assert_eq!(output["packets"], serde_json::json!([]));
    let (_, output) = submit(handle, &frame(32));
    assert_eq!(
        output["packets"],
        serde_json::json!([{"t": "fn.done", "task": 7, "results": [30.5]}])
    );
    // One the game does not have fails at once; a resource that stops lets go of its page.
    let (_, output) = submit(
        handle,
        r#"{"op":"run","resource":"hud","task":8,"function":"nope","args":[]}"#,
    );
    assert_eq!(output["packets"][0]["t"], "fn.failed");
    let (_, output) = submit(handle, r#"{"op":"forget","resource":"hud"}"#);
    assert_eq!(
        output["pages"],
        serde_json::json!([{"t": "release", "resource": "hud"}])
    );
    romevi_script_destroy(handle);
}

/// A frame may carry the server's clock or leave it out: `Timer.ServerNow` is nil without it.
#[test]
fn a_frame_carries_the_server_s_clock_or_leaves_it_out() {
    let handle = romevi_script_create(Some(game));
    let source = "function()\n  local before = Timer.ServerNow()\n  Thread.Wait(0)\n  return before == nil, Timer.ServerNow()\nend";
    let function = Function {
        hash: Function::hash_of("hud/server.lua", 1, source),
        source: source.into(),
        file: "hud/server.lua".into(),
        line: 1,
        names: vec!["Clock".into()],
    };
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function,
        "compatible": false});
    assert_eq!(submit(handle, &define.to_string()).0, 0);
    let run = serde_json::json!({"op": "run", "resource": "hud", "task": 3,
        "function": function.hash, "args": []});
    assert_eq!(submit(handle, &run.to_string()).0, 0);
    // The run starts in a frame without the clock, and ends in one with it.
    let without = serde_json::json!({"op": "frame", "milliseconds": 16, "keys": {}});
    let (_, output) = submit(handle, &without.to_string());
    assert_eq!(output["packets"], serde_json::json!([]));
    let with = serde_json::json!({"op": "frame", "milliseconds": 32, "server_clock": 90_000,
        "keys": {}});
    let (_, output) = submit(handle, &with.to_string());
    assert_eq!(
        output["packets"],
        serde_json::json!([{"t": "fn.done", "task": 3, "results": [true, 90_000]}])
    );
    romevi_script_destroy(handle);
}

#[test]
fn a_function_of_the_scripting_api_gets_handles_and_vectors_and_gives_back_vectors() {
    let handle = romevi_script_create(Some(game));
    let source = "function(ped, at)\n  local mine = Native.Player.PLAYER_PED_ID()\n  Nui.Send({ same = mine == ped })\n  Server.Report({ at = at })\n  Thread.Wait(0)\n  return Native.Entity.GET_ENTITY_COORDS(ped, true) + at\nend";
    let function = Function {
        hash: Function::hash_of("hud/server.lua", 2, source),
        source: source.into(),
        file: "hud/server.lua".into(),
        line: 2,
        names: Vec::new(),
    };
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function,
        "compatible": false});
    assert_eq!(submit(handle, &define.to_string()).0, 0);
    // A run of `fn:Run`: the player arrives as the game's handle for their ped.
    let task = 9;
    let run = serde_json::json!({"op": "run", "resource": "hud", "task": task,
        "function": function.hash,
        "args": [{"romevi:handle": "000000000000000000000000000000A1"}, {"x": 1.0, "y": 2.0, "z": 3.0}]});
    assert_eq!(submit(handle, &run.to_string()).0, 0);
    let frame = |milliseconds: u64| {
        serde_json::json!({"op": "frame", "milliseconds": milliseconds, "keys": {}}).to_string()
    };
    let (_, output) = submit(handle, &frame(16));
    assert_eq!(
        output["pages"],
        serde_json::json!([{"t": "message", "resource": "hud", "data": {"same": true}}])
    );
    assert_eq!(
        output["packets"],
        serde_json::json!([{"t": "fn.report", "task": task, "data": {"at": {"x": 1.0, "y": 2.0, "z": 3.0}}}])
    );
    let (_, output) = submit(handle, &frame(32));
    assert_eq!(
        output["packets"],
        serde_json::json!([{"t": "fn.done", "task": task, "results": [{"x": 11.0, "y": 22.0, "z": 33.0}]}])
    );
    romevi_script_destroy(handle);
}

#[test]
fn a_function_defined_on_one_thread_runs_and_waits_on_others() {
    // The game ticks its scripts on whichever worker thread is free: the define, the run and
    // each frame come from a different thread here, and the run still finds its function and
    // goes on from its wait.
    let handle = romevi_script_create(Some(game));
    let source = "function(offset)\n  local ped = Native.Player.PLAYER_PED_ID()\n  Thread.Wait(0)\n  return Native.Entity.GET_ENTITY_COORDS(ped, true).z + offset\nend";
    let function = Function {
        hash: Function::hash_of("hud/server.lua", 9, source),
        source: source.into(),
        file: "hud/server.lua".into(),
        line: 9,
        names: Vec::new(),
    };
    let on_another_thread = |text: String| {
        std::thread::spawn(move || submit(handle, &text))
            .join()
            .unwrap()
    };
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function,
        "compatible": false});
    assert_eq!(on_another_thread(define.to_string()).0, 0);
    let run = serde_json::json!({"op": "run", "resource": "hud", "task": 11,
        "function": function.hash, "args": [0.25]});
    let (status, output) = on_another_thread(run.to_string());
    assert_eq!(status, 0, "{output}");
    assert_eq!(
        output["packets"],
        serde_json::json!([]),
        "the run was taken"
    );
    let frame = |milliseconds: u64| {
        serde_json::json!({"op": "frame", "milliseconds": milliseconds, "keys": {}}).to_string()
    };
    let (_, output) = on_another_thread(frame(16));
    assert_eq!(output["packets"], serde_json::json!([]));
    let (_, output) = on_another_thread(frame(32));
    assert_eq!(
        output["packets"],
        serde_json::json!([{"t": "fn.done", "task": 11, "results": [30.25]}])
    );
    std::thread::spawn(move || romevi_script_destroy(handle))
        .join()
        .unwrap();
    // Destroyed from another thread too: the handle is gone.
    assert_eq!(submit_status(handle), -1);
}

/// The status of a request that is valid whenever the handle is.
fn submit_status(handle: u64) -> i32 {
    let text = r#"{"op":"forget","resource":"hud"}"#;
    // SAFETY: the text lives for the call.
    unsafe { romevi_script_request(handle, text.as_ptr(), text.len()) }
}

#[test]
fn abi_4_takes_in_game_operations_only_and_refuses_bad_calls() {
    assert_eq!(romevi_script_abi_version(), 4);
    let handle = romevi_script_create(None);
    assert_ne!(handle, 0);
    let (status, output) = submit(handle, r#"{"op":"forget","resource":"hud"}"#);
    assert_eq!(status, 0, "{output}");
    assert_eq!(output["logs"], serde_json::json!([]));
    for retired in [
        r#"{"op":"start","resource":"hud","files":{}}"#,
        r#"{"op":"event","resource":"hud","name":"x","args":[]}"#,
        r#"{"op":"tick","milliseconds":16}"#,
    ] {
        let (status, output) = submit(handle, retired);
        assert_eq!(status, 1, "{retired}");
        assert!(
            output["errors"]
                .as_array()
                .is_some_and(|errors| !errors.is_empty())
        );
    }
    let (status, output) = submit(handle, r#"{"op":"forget","resource":"hud","extra":1}"#);
    assert_eq!(status, 1, "{output}");
    let (status, output) = submit(
        handle,
        r#"{"op":"callback","resource":"hud","name":"pick","id":5,"body":{}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(output["pages"][0]["status"], 404);
    assert_eq!(submit(handle, "{bad").0, 1);
    // SAFETY: a null pointer is refused before anything is read.
    assert_eq!(
        unsafe { romevi_script_request(handle, std::ptr::null(), 3) },
        -1
    );
    // A length past the limit is refused before the buffer is read, so a short one is safe.
    let short = *b"{";
    // SAFETY: as above: nothing is read.
    assert_eq!(
        unsafe { romevi_script_request(handle, short.as_ptr(), 64 * 1024 * 1024 + 1) },
        -1
    );
    // A buffer one byte short gets the length and nothing written.
    submit(handle, r#"{"op":"forget","resource":"hud"}"#);
    // SAFETY: a null buffer only asks the length.
    let length = unsafe { romevi_script_read(handle, std::ptr::null_mut(), 0) };
    let mut buffer = vec![0u8; length - 1];
    // SAFETY: `buffer` has `length - 1` writable bytes of its own.
    let given = unsafe { romevi_script_read(handle, buffer.as_mut_ptr(), buffer.len()) };
    assert_eq!(given, length);
    assert!(buffer.iter().all(|byte| *byte == 0));
    romevi_script_destroy(handle);
    assert_eq!(submit_status(handle), -1);
}

#[test]
fn at_most_16_instances_live_at_once() {
    // A registry of its own: the other tests make instances in the shared one meanwhile.
    let mut registry = BTreeMap::new();
    let made: Vec<u64> = (0..16).map(|_| create_in(&mut registry, None)).collect();
    assert!(made.iter().all(|handle| *handle != 0));
    assert_eq!(create_in(&mut registry, None), 0, "a 17th is refused");
    registry.remove(&made[0]);
    let again = create_in(&mut registry, None);
    assert!(
        again != 0 && !made.contains(&again),
        "a handle is never given twice"
    );
}

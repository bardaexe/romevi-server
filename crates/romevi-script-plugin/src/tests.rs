use super::*;

fn submit(handle: u64, text: &str) -> (i32, serde_json::Value) {
    // SAFETY: owned input and output buffers remain live for both ABI calls.
    let status = unsafe { romevi_script_request(handle, text.as_ptr(), text.len()) };
    let length = unsafe { romevi_script_read(handle, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0u8; length];
    unsafe { romevi_script_read(handle, bytes.as_mut_ptr(), bytes.len()) };
    (status, serde_json::from_slice(&bytes).unwrap())
}

// phase 6: delete with the old API (the client-script operations go; the bad handle and packet
// checks stay with the in-game operations)
#[test]
fn abi_runs_lua_events_and_rejects_bad_handles_and_packets() {
    assert_eq!(romevi_script_abi_version(), 2);
    let handle = romevi_script_create(None);
    assert_ne!(handle, 0);
    let request = serde_json::json!({"op":"start","name":"test","files":{
        "manifest.lua":"client_script 'client.lua'\nlegacy_client_scripts 'yes'",
        "client.lua":"RegisterNetEvent('ping', function(value) TriggerServerEvent('pong',value) end)"
    }}).to_string();
    assert_eq!(submit(handle, &request).0, 0);
    let (status, output) = submit(handle, r#"{"op":"event","name":"ping","args":[42]}"#);
    assert_eq!(status, 0);
    assert_eq!(output["events"][0]["direction"], "server");
    assert_eq!(output["events"][0]["name"], "pong");
    assert_eq!(output["events"][0]["args"][0], 42);
    assert_eq!(submit(handle, "{bad").0, 1);
    // SAFETY: null is explicitly refused before any pointer is dereferenced.
    assert_eq!(
        unsafe { romevi_script_request(handle, std::ptr::null(), 3) },
        -1
    );
    romevi_script_destroy(handle);
    // SAFETY: this live buffer is readable; the destroyed handle is refused.
    assert_eq!(
        unsafe { romevi_script_request(handle, b"{}".as_ptr(), 2) },
        -1
    );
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
    assert!(["legacy", "hud"].contains(&resource), "{resource}");
    let table = romevi_session::natives::table();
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

// phase 6: delete with the old API
#[test]
fn a_fivem_client_script_runs_through_the_abi_with_the_game_s_natives() {
    let handle = romevi_script_create(Some(game));
    let request = serde_json::json!({"op":"start","name":"legacy","files":{
        "manifest.lua":"legacy_client_scripts 'yes'\nclient_scripts {\n  'client.lua',\n}\n",
        "client.lua":r#"
            local shots = 0
            RegisterNetEvent('legacy:where', function()
                shots += 1
                local coords = GetEntityCoords(PlayerPedId())
                local far = #(coords - vector3(10.0, 20.0, 26.0))
                TriggerServerEvent('legacy:here', coords.x, far, shots, `adder`)
            end)
            RegisterNetEvent('legacy:bad', function() SetEntityHeading(PlayerPedId(), 1.0) end)
        "#
    }})
    .to_string();
    let (status, output) = submit(handle, &request);
    assert_eq!(status, 0, "{output}");
    let (status, output) = submit(handle, r#"{"op":"event","name":"legacy:where","args":[]}"#);
    assert_eq!(status, 0, "{output}");
    assert_eq!(output["errors"], serde_json::json!([]));
    assert_eq!(output["events"][0]["name"], "legacy:here");
    assert_eq!(
        output["events"][0]["args"],
        serde_json::json!([10.0, 4.0, 1, 3078201489u32])
    );
    // A native the game refuses is the script's error, with the game's reason, which names
    // the native once.
    let (_, output) = submit(handle, r#"{"op":"event","name":"legacy:bad","args":[]}"#);
    assert!(
        output["errors"][0].as_str().is_some_and(|error| error
            .contains("SET_ENTITY_HEADING: refused for legacy")
            && error.matches("SET_ENTITY_HEADING").count() == 1),
        "{output}"
    );
    romevi_script_destroy(handle);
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
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function});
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
    let define = serde_json::json!({"op": "define", "resource": "hud", "function": function});
    assert_eq!(submit(handle, &define.to_string()).0, 0);
    // A run of `fn:Run` (its id says so): the player arrives as the game's handle for their ped.
    let task = (1u64 << 62) | 9;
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

// phase 6: delete with the old API
#[test]
fn a_legacy_script_drives_its_own_page_in_the_game() {
    let handle = romevi_script_create(None);
    let request = serde_json::json!({"op":"start","name":"menu","files":{
        "manifest.lua":"legacy_client_scripts 'yes'\nclient_scripts {\n  'client.lua',\n}\n",
        "client.lua":r#"
            RegisterNUICallback('pick', function(data, cb)
                SetNuiFocus(false, false)
                cb({ picked = data.item })
            end)
            RegisterNetEvent('menu:open', function()
                SendNUIMessage({ open = true })
                SetNuiFocus(true, true)
            end)
        "#
    }})
    .to_string();
    let (status, output) = submit(handle, &request);
    assert_eq!(status, 0, "{output}");
    assert_eq!(
        output["pages"],
        serde_json::json!([{"t": "callback", "resource": "menu", "name": "pick"}])
    );
    let (_, output) = submit(handle, r#"{"op":"event","name":"menu:open","args":[]}"#);
    assert_eq!(
        output["pages"],
        serde_json::json!([
            {"t": "message", "resource": "menu", "data": {"open": true}},
            {"t": "focus", "resource": "menu", "focus": true, "cursor": true},
        ])
    );
    let (_, output) = submit(
        handle,
        r#"{"op":"callback","resource":"menu","name":"pick","id":3,"body":{"item":"car"}}"#,
    );
    assert_eq!(
        output["pages"],
        serde_json::json!([
            {"t": "focus", "resource": "menu", "focus": false, "cursor": false},
            {"t": "reply", "id": 3, "status": 200, "body": {"picked": "car"}},
        ])
    );
    let (_, output) = submit(handle, r#"{"op":"stop","name":"menu"}"#);
    assert_eq!(
        output["pages"],
        serde_json::json!([{"t": "release", "resource": "menu"}])
    );
    romevi_script_destroy(handle);
}

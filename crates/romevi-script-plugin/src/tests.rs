use super::*;

fn submit(handle: u64, text: &str) -> (i32, serde_json::Value) {
    // SAFETY: owned input and output buffers remain live for both ABI calls.
    let status = unsafe { romevi_script_request(handle, text.as_ptr(), text.len()) };
    let length = unsafe { romevi_script_read(handle, std::ptr::null_mut(), 0) };
    let mut bytes = vec![0u8; length];
    unsafe { romevi_script_read(handle, bytes.as_mut_ptr(), bytes.len()) };
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn abi_runs_lua_events_and_rejects_bad_handles_and_packets() {
    assert_eq!(romevi_script_abi_version(), 1);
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

/// A game that answers natives through the bridge, as `romevi-client` does: operation 0 with
/// the native's hash, the checked arguments in, the results out.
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
    let table = romevi_session::natives::table();
    let reply = match (operation, table.by_hash(hash).map(|native| native.name)) {
        (0, Some("PLAYER_PED_ID")) => r#"["000000000000000000000000000000A1"]"#.to_owned(),
        // Coordinates of the entity it was asked about, so the test sees the argument arrive.
        (0, Some("GET_ENTITY_COORDS")) => {
            let args: Vec<serde_json::Value> = serde_json::from_slice(input).unwrap();
            assert_eq!(args[0], "000000000000000000000000000000A1");
            r#"[{"x":10.0,"y":20.0,"z":30.0}]"#.to_owned()
        }
        (4, _) => "[]".to_owned(),
        _ => return -1,
    };
    output[..reply.len()].copy_from_slice(reply.as_bytes());
    reply.len() as isize
}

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
    // A native the game refuses is the script's error, with the native's name.
    let (_, output) = submit(handle, r#"{"op":"event","name":"legacy:bad","args":[]}"#);
    assert!(
        output["errors"][0]
            .as_str()
            .is_some_and(|error| error.contains("SET_ENTITY_HEADING")),
        "{output}"
    );
    romevi_script_destroy(handle);
}

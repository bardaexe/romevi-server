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
        "manifest.lua":"client_script 'client.lua'",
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

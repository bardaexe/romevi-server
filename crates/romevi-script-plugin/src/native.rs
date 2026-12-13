use romevi_script::Game;

/// Host callback. Operation 1 runs a game native for a resource's script: the value is its
/// hash, the input `{"resource": name, "args": [...]}` (the arguments as JSON in the wire form
/// of `romevi_session::natives`), the output its results as a JSON array, or
/// `{"error": reason}` when the game refused or the native failed. Operation 0 is the same
/// with the arguments alone as input, from a runtime that does not name the resource. There
/// is no other operation.
/// Return JSON byte length, or a negative value on failure. The output buffer
/// has 64 KiB capacity. Callbacks run synchronously on the creating thread.
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;
pub(crate) struct Bridge(pub NativeBridge);

impl Bridge {
    fn call(
        &self,
        operation: (u32, u64),
        input: &serde_json::Value,
    ) -> Result<Vec<serde_json::Value>, String> {
        let input = serde_json::to_vec(input).map_err(|e| e.to_string())?;
        let mut output = vec![0u8; 65536];
        // SAFETY: host guarantees the callback ABI and lifetime. Both buffers are
        // initialized, disjoint, and live throughout the synchronous call.
        let length = unsafe {
            (self.0)(
                operation.0,
                operation.1,
                input.as_ptr(),
                input.len(),
                output.as_mut_ptr(),
                output.len(),
            )
        };
        let length = usize::try_from(length).map_err(|_| "host refused native".to_owned())?;
        let bytes = output
            .get(..length)
            .ok_or_else(|| "host native reply exceeds capacity".to_owned())?;
        match serde_json::from_slice(bytes).map_err(|e| e.to_string())? {
            serde_json::Value::Array(results) => Ok(results),
            serde_json::Value::Object(mut reply) => match reply.remove("error") {
                Some(serde_json::Value::String(error)) => Err(error),
                _ => Err("host native reply is malformed".to_owned()),
            },
            _ => Err("host native reply is malformed".to_owned()),
        }
    }
}

impl Game for Bridge {
    fn invoke(
        &self,
        resource: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        self.call(
            (1, hash),
            &serde_json::json!({"resource": resource, "args": args}),
        )
    }
}

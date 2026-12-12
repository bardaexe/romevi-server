use romevi_script::Game;

/// Host callback: 0 = legacy invoke, 1 = local ped, 2 = coordinates,
/// 3 = trusted resource-scoped invoke, 4 = resource cleanup.
/// Return JSON byte length, or a negative value on failure. The output buffer
/// has 64 KiB capacity. Callbacks run synchronously on the creating thread.
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;
pub(crate) struct Bridge(pub NativeBridge);

impl Bridge {
    fn call<T: serde::de::DeserializeOwned>(
        &self,
        operation: (u32, u64),
        args: &[serde_json::Value],
    ) -> Result<T, String> {
        let input = serde_json::to_vec(args).map_err(|e| e.to_string())?;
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
        serde_json::from_slice(bytes).map_err(|e| e.to_string())
    }
}

impl Game for Bridge {
    fn invoke(
        &self,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        self.call((0, hash), &args)
    }
    fn invoke_for(
        &self,
        resource: &str,
        operation: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        self.call(
            (3, operation),
            &[serde_json::json!(resource), serde_json::json!(args)],
        )
    }
    fn release_resource(&self, resource: &str) -> Result<(), String> {
        let _: Vec<serde_json::Value> = self.call((4, 0), &[serde_json::json!(resource)])?;
        Ok(())
    }
    fn player_ped(&self) -> u64 {
        self.call((1, 0), &[]).unwrap_or(0)
    }
    fn coords(&self, entity: u64) -> Result<[f32; 3], String> {
        self.call((2, entity), &[])
    }
}

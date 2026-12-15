// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Stable C ABI around the Lua VMs of in-game functions in a player's game. No server
//! dependency or network access.
use romevi_script::ingame::Runner;
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
mod native;
pub use native::NativeBridge;

/// 4: in-game functions only (`define` to `frame`, `callback`); `logs`, `errors`, `packets` and
/// `pages` out; a handle's calls may come from any thread, one at a time. 3 held each handle to
/// the thread that made it; 2 also ran client scripts (`start`, `stop`, `event`, `tick`).
pub const ABI_VERSION: u32 = 4;
const MAX_PACKET: usize = 64 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);
static INSTANCES: OnceLock<Mutex<BTreeMap<u64, Instance>>> = OnceLock::new();

/// One runtime: its Lua states are only ever used under the [`instances`] lock, so a call may
/// come from whichever thread the game ticks its scripts on (the game moves its script tick
/// between worker threads from frame to frame).
struct Instance {
    functions: Runner,
    output: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    /// In-game functions (romevi_script::ingame): the server's `fn.*` packets, and a frame.
    Define {
        resource: String,
        function: Function,
    },
    Forget {
        resource: String,
    },
    Run {
        resource: String,
        task: u64,
        function: String,
        args: Vec<serde_json::Value>,
    },
    Send {
        resource: String,
        task: u64,
        data: serde_json::Value,
    },
    Cancel {
        resource: String,
        task: u64,
    },
    Frame {
        milliseconds: u64,
        keys: Keys,
    },
    /// The resource's page called `name`, which code in this game took.
    Callback {
        resource: String,
        name: String,
        id: u64,
        body: serde_json::Value,
    },
}

/// `print` in an in-game function.
#[derive(Serialize)]
struct Log {
    resource: String,
    message: String,
}

#[derive(Serialize, Default)]
struct Output {
    logs: Vec<Log>,
    errors: Vec<String>,
    /// For the server: what in-game functions' runs gave back.
    packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    pages: Vec<Page>,
}

fn instances() -> &'static Mutex<BTreeMap<u64, Instance>> {
    INSTANCES.get_or_init(Mutex::default)
}

#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_create(bridge: Option<NativeBridge>) -> u64 {
    let Ok(mut instances) = instances().lock() else {
        return 0;
    };
    if instances.len() >= 16 {
        return 0;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    instances.insert(
        id,
        Instance {
            functions: Runner::new(
                bridge
                    .map(|bridge| Arc::new(native::Bridge(bridge)) as Arc<dyn romevi_script::Game>),
            ),
            output: Vec::new(),
        },
    );
    id
}

/// Submit UTF-8 JSON. Status 0 = success, 1 = command error, -1 = invalid call.
/// # Safety
/// `data` must point to `length` readable bytes for this call. Calls for a handle may come
/// from any thread; they are taken one at a time. The host callback must not re-enter this DLL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_script_request(handle: u64, data: *const u8, length: usize) -> i32 {
    if data.is_null() || length > MAX_PACKET {
        return -1;
    }
    // SAFETY: the C ABI caller provides a readable buffer of the checked length.
    let data = unsafe { std::slice::from_raw_parts(data, length) };
    std::panic::catch_unwind(|| submit(handle, data)).unwrap_or(-1)
}

fn submit(handle: u64, data: &[u8]) -> i32 {
    let Ok(mut instances) = instances().lock() else {
        return -1;
    };
    let Some(instance) = instances.get_mut(&handle) else {
        return -1;
    };
    let result = serde_json::from_slice::<Request>(data)
        .map_err(|e| e.to_string())
        .and_then(|request| instance.apply(request));
    let mut output = Output::default();
    let turn = instance.functions.take();
    output.packets = turn.packets;
    output.pages = turn.pages;
    output.errors = turn.errors;
    output.logs = turn
        .logs
        .into_iter()
        .map(|(resource, message)| Log { resource, message })
        .collect();
    let status = match result {
        Ok(()) => 0,
        Err(error) => {
            output.errors.push(error);
            1
        }
    };
    match serde_json::to_vec(&output) {
        Ok(bytes) => instance.output = bytes,
        Err(_) => return -1,
    }
    status
}

/// Read the previous reply. Null/short buffers return the required length.
/// # Safety
/// A non-null `output` must point to `capacity` writable bytes. The buffer may
/// not alias DLL-owned storage; this call never retains the pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_script_read(
    handle: u64,
    output: *mut u8,
    capacity: usize,
) -> usize {
    let Ok(instances) = instances().lock() else {
        return 0;
    };
    let Some(instance) = instances.get(&handle) else {
        return 0;
    };
    let length = instance.output.len();
    if output.is_null() || capacity < length {
        return length;
    }
    // SAFETY: caller provides a disjoint writable buffer; source lives under the lock.
    unsafe { std::ptr::copy_nonoverlapping(instance.output.as_ptr(), output, length) };
    length
}

#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_destroy(handle: u64) {
    if let Ok(mut instances) = instances().lock() {
        instances.remove(&handle);
    }
}

impl Instance {
    fn apply(&mut self, request: Request) -> Result<(), String> {
        match request {
            Request::Define { resource, function } => {
                self.functions.define(&resource, &function);
                Ok(())
            }
            Request::Forget { resource } => {
                self.functions.forget(&resource);
                Ok(())
            }
            Request::Run {
                resource,
                task,
                function,
                args,
            } => {
                self.functions.run(&resource, task, &function, args);
                Ok(())
            }
            Request::Send {
                resource,
                task,
                data,
            } => {
                self.functions.send(&resource, task, data);
                Ok(())
            }
            Request::Cancel { resource, task } => {
                self.functions.cancel(&resource, task);
                Ok(())
            }
            Request::Frame { milliseconds, keys } => {
                self.functions.frame(
                    std::time::Duration::from_millis(milliseconds),
                    keys,
                    std::time::Duration::from_millis(2),
                );
                Ok(())
            }
            Request::Callback {
                resource,
                name,
                id,
                body,
            } => {
                // One the resource's code here did not take is answered 404.
                self.functions.callback(&resource, &name, id, &body);
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;

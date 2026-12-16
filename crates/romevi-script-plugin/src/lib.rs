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
    time::Duration,
};
mod native;
pub use native::NativeBridge;
/// 4: in-game functions only (`define` to `frame`, `callback`); `logs`, `errors`, `packets` and
/// `pages` out; a handle's calls may come from any thread, one at a time. 3 held each handle to
/// the thread that made it; 2 also ran client scripts (`start`, `stop`, `event`, `tick`).
pub const ABI_VERSION: u32 = 4;
/// `print` in an in-game function.
#[derive(Serialize)]
struct Log {
    resource: String,
    message: String,
}

/// The largest request taken.
const MAX_PACKET: usize = 64 * 1024 * 1024;
/// The most instances alive at once.
const MAX_INSTANCES: usize = 16;
/// The time all in-game functions of one frame may take together.
const FRAME_BUDGET: Duration = Duration::from_millis(2);
/// [`romevi_script_request`]'s answer: the request was applied.
const REQUEST_APPLIED: i32 = 0;
/// [`romevi_script_request`]'s answer: the request could not be read or applied.
const REQUEST_FAILED: i32 = 1;
/// [`romevi_script_request`]'s answer: the call itself is not valid.
const REQUEST_INVALID: i32 = -1;
/// [`romevi_script_create`]'s answer when no instance was made; never a handle.
const NO_HANDLE: u64 = 0;

/// The next handle; 0 ([`NO_HANDLE`]) is never one, and none is given twice.
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Every instance, by handle. Their Lua states are only used under this lock, so a handle's
/// calls may come from any thread.
static INSTANCES: OnceLock<Mutex<BTreeMap<u64, Instance>>> = OnceLock::new();

/// One runtime: the game's in-game functions, and the reply to its last request.
struct Instance {
    runner: Runner,
    reply: Vec<u8>,
}

fn instances() -> &'static Mutex<BTreeMap<u64, Instance>> {
    INSTANCES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// The version of this interface.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_abi_version() -> u32 {
    ABI_VERSION
}

/// A new instance whose natives go through `bridge` (none: no natives): its handle, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_create(bridge: Option<NativeBridge>) -> u64 {
    match instances().lock() {
        Ok(mut instances) => create_in(&mut instances, bridge),
        Err(_) => NO_HANDLE,
    }
}

/// A new instance in `instances`: its handle, or 0 when there are as many as there may be.
fn create_in(instances: &mut BTreeMap<u64, Instance>, bridge: Option<NativeBridge>) -> u64 {
    if instances.len() >= MAX_INSTANCES {
        return NO_HANDLE;
    }
    let game =
        bridge.map(|bridge| Arc::new(native::Bridge(bridge)) as Arc<dyn romevi_script::Game>);
    let handle = NEXT.fetch_add(1, Ordering::Relaxed);
    instances.insert(
        handle,
        Instance {
            runner: Runner::new(game),
            reply: Vec::new(),
        },
    );
    handle
}

/// One request (UTF-8 JSON) for instance `handle`: 0 when it was applied, 1 when it could not
/// be read or applied, -1 for a call that is not valid. Its reply is read with
/// [`romevi_script_read`].
///
/// # Safety
///
/// `data` must point to `length` readable bytes for the duration of this call. Calls for a
/// handle may come from any thread and are taken one at a time. The host's native callback must
/// not call back into this library.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_script_request(handle: u64, data: *const u8, length: usize) -> i32 {
    if data.is_null() || length > MAX_PACKET {
        return REQUEST_INVALID;
    }
    // SAFETY: the caller guarantees `length` readable bytes at `data` for this call.
    let bytes = unsafe { std::slice::from_raw_parts(data, length) };
    std::panic::catch_unwind(|| submit(handle, bytes)).unwrap_or(REQUEST_INVALID)
}

fn submit(handle: u64, bytes: &[u8]) -> i32 {
    let Ok(mut instances) = instances().lock() else {
        return REQUEST_INVALID;
    };
    let Some(instance) = instances.get_mut(&handle) else {
        return REQUEST_INVALID;
    };
    let failed = serde_json::from_slice::<Request>(bytes)
        .map_err(|error| error.to_string())
        .map(|request| instance.apply(request))
        .err();
    let turn = instance.runner.take();
    let mut errors = turn.errors;
    let status = match failed {
        Some(why) => {
            errors.push(why);
            REQUEST_FAILED
        }
        None => REQUEST_APPLIED,
    };
    let output = Output {
        logs: turn
            .logs
            .into_iter()
            .map(|(resource, message)| Log { resource, message })
            .collect(),
        errors,
        packets: turn.packets,
        pages: turn.pages,
    };
    match serde_json::to_vec(&output) {
        Ok(reply) => {
            instance.reply = reply;
            status
        }
        Err(_) => REQUEST_INVALID,
    }
}

/// Copy the reply to the last request of instance `handle` into `output` when it fits in
/// `capacity` bytes; its length either way (0 for a handle that does not exist).
///
/// # Safety
///
/// A non-null `output` must point to `capacity` writable bytes that are not inside this
/// library's own storage. The pointer is not kept after the call.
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
    let reply = &instance.reply;
    if output.is_null() || capacity < reply.len() {
        return reply.len();
    }
    // SAFETY: the caller guarantees `capacity` writable bytes at `output`, apart from the
    // reply, and `capacity` is at least the reply's length.
    unsafe { std::ptr::copy_nonoverlapping(reply.as_ptr(), output, reply.len()) };
    reply.len()
}

/// End instance `handle`, from any thread.
#[unsafe(no_mangle)]
pub extern "C" fn romevi_script_destroy(handle: u64) {
    let removed = match instances().lock() {
        Ok(mut instances) => instances.remove(&handle),
        Err(_) => None,
    };
    // Its Lua states go after the lock is let go.
    drop(removed);
}

/// What the host asks of an instance.
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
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
    Callback {
        resource: String,
        name: String,
        id: u64,
        body: serde_json::Value,
    },
}

impl Instance {
    /// Hand the request to the runner; it reports problems in its turn.
    fn apply(&mut self, request: Request) {
        let runner = &mut self.runner;
        match request {
            Request::Define { resource, function } => runner.define(&resource, &function),
            Request::Forget { resource } => runner.forget(&resource),
            Request::Run {
                resource,
                task,
                function,
                args,
            } => runner.run(&resource, task, &function, args),
            Request::Send {
                resource,
                task,
                data,
            } => runner.send(&resource, task, data),
            Request::Cancel { resource, task } => runner.cancel(&resource, task),
            Request::Frame { milliseconds, keys } => {
                runner.frame(Duration::from_millis(milliseconds), keys, FRAME_BUDGET);
            }
            Request::Callback {
                resource,
                name,
                id,
                body,
            } => runner.callback(&resource, &name, id, &body),
        }
    }
}

/// The reply to one request.
#[derive(Serialize)]
struct Output {
    logs: Vec<Log>,
    errors: Vec<String>,
    packets: Vec<ToServer>,
    pages: Vec<Page>,
}

#[cfg(test)]
mod bridge_pins;
#[cfg(test)]
mod tests;

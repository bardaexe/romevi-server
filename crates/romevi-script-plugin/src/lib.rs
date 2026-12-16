// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Stable C ABI around the Lua VMs of in-game functions in a player's game. No server
//! dependency or network access.
use romevi_script::ingame::Runner;
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize}; // B-g stub
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
mod native; // B-g stub
pub use native::NativeBridge; // B-g stub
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

#[unsafe(no_mangle)] pub extern "C" fn romevi_script_create(bridge: Option<NativeBridge>) -> u64 { todo!("B-g §9.4 romevi_script_create") }
#[unsafe(no_mangle)] pub unsafe extern "C" fn romevi_script_request(handle: u64, data: *const u8, length: usize) -> i32 { todo!("B-g §9.5 romevi_script_request") }
#[unsafe(no_mangle)] pub unsafe extern "C" fn romevi_script_read(handle: u64, output: *mut u8, capacity: usize) -> usize { todo!("B-g §9.6 romevi_script_read") }
#[unsafe(no_mangle)] pub extern "C" fn romevi_script_destroy(handle: u64) { todo!("B-g §9.7 romevi_script_destroy") }
#[cfg(test)] // B-g stub
mod tests; // B-g stub

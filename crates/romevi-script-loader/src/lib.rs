// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Loads a trusted local runtime module, for the in-game functions servers send; Lua resources
//! never choose DLL paths.
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize}; // B-g stub
use std::{path::Path, sync::OnceLock};
pub mod functions;
/// The runtime module's ABI this host speaks (`romevi_script.h`).
pub const ABI_VERSION: u32 = 4;

static LOGGER: OnceLock<fn(&str, &str)> = OnceLock::new();

/// Where `print` in an in-game function goes: `logger(resource, message)`. The first one stays.
pub fn register_logger(logger: fn(&str, &str)) -> bool {
    LOGGER.set(logger).is_ok()
}

pub(crate) fn log(resource: &str, message: &str) {
    if let Some(logger) = LOGGER.get() {
        logger(resource, message);
    }
}

pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize; // B-g §8.1 NativeBridge
#[derive(Debug, thiserror::Error)] pub enum Error { #[error("the runtime DLL is to be rewritten (B-g §8.2)")] Pending } // B-g §8.2 Error

#[derive(Clone, Debug, PartialEq)] pub struct Callback { pub resource: String, pub name: String, pub id: u64, pub body: serde_json::Value } // B-g §8.4 Callback
#[derive(Clone, Debug, Deserialize)] pub struct Log { pub resource: String, pub message: String } // B-g §8.5 Log
#[derive(Debug, Deserialize)] // B-g stub
pub struct Output {
    pub logs: Vec<Log>,
    pub errors: Vec<String>,
    /// For the server: what in-game functions' runs gave back.
    #[serde(default)]
    pub packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    #[serde(default)]
    pub pages: Vec<Page>,
}

/// Load the runtime the owner installed beside the framework (`ROMEVI_SCRIPT_PLUGIN`).
pub(crate) fn load_local(bridge: Option<NativeBridge>) -> Result<Plugin, String> {
    std::env::var_os("ROMEVI_SCRIPT_PLUGIN")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| {
            "ROMEVI_SCRIPT_PLUGIN must name the trusted local Lua runtime DLL".to_owned()
        })
        .and_then(|path| Plugin::load(&path, bridge).map_err(|error| error.to_string()))
}
pub struct Plugin { _private: () } // B-g §8.6 Plugin
impl Plugin { // B-g §8.7 Plugin
    pub fn load(path: &Path, bridge: Option<NativeBridge>) -> Result<Self, Error> { todo!("B-g §8.7 load") }
    pub fn define(&mut self, resource: &str, function: &Function) -> Result<Output, Error> { todo!("B-g §8.8 define") }
    pub fn forget(&mut self, resource: &str) -> Result<Output, Error> { todo!("B-g §8.8 forget") }
    pub fn run(&mut self, resource: &str, task: u64, function: &str, args: &[serde_json::Value]) -> Result<Output, Error> { todo!("B-g §8.8 run") }
    pub fn send(&mut self, resource: &str, task: u64, data: &serde_json::Value) -> Result<Output, Error> { todo!("B-g §8.8 send") }
    pub fn cancel(&mut self, resource: &str, task: u64) -> Result<Output, Error> { todo!("B-g §8.8 cancel") }
    pub fn frame(&mut self, now: std::time::Duration, keys: &Keys) -> Result<Output, Error> { todo!("B-g §8.8 frame") }
    pub fn callback(&mut self, callback: &Callback) -> Result<Output, Error> { todo!("B-g §8.8 callback") }
} // B-g §8.7 Plugin

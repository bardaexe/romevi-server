// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Loads a trusted local runtime module, for the in-game functions servers send; Lua resources
//! never choose DLL paths.
use romevi_session::packet::{Function, Keys};
use std::{path::Path, sync::OnceLock};

use entries::{Destroy, Entries, Read, Submit, open};
pub use error::Error;
use messages::Request;
pub use messages::{Callback, Log, Output};

mod entries;
mod error;
pub mod functions;
mod messages;
/// The runtime module's ABI this host speaks (`romevi_script.h`).
pub const ABI_VERSION: u32 = 5;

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

/// The game's callback for natives (`RomeviNativeBridge`): operation, hash, input, input
/// length, output, output capacity; the bytes written, negative on refusal.
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;

/// The largest request sent to the runtime.
const MAX_REQUEST: usize = 64 * 1024 * 1024;
/// The largest reply taken from it.
const MAX_REPLY: usize = 1024 * 1024;

/// Load the runtime the owner installed beside the framework (`ROMEVI_SCRIPT_PLUGIN`).
pub(crate) fn load_local(bridge: Option<NativeBridge>) -> Result<Plugin, String> {
    std::env::var_os("ROMEVI_SCRIPT_PLUGIN")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| {
            "ROMEVI_SCRIPT_PLUGIN must name the trusted local Lua runtime DLL".to_owned()
        })
        .and_then(|path| Plugin::load(&path, bridge).map_err(|error| error.to_string()))
}
/// One instance of the runtime in a loaded module. Calls take `&mut self`: one at a time.
pub struct Plugin {
    handle: u64,
    request: Submit,
    read: Read,
    destroy: Destroy,
    /// Unloaded only after `destroy` ran (fields drop after `Drop::drop`).
    _library: libloading::Library,
}

impl Plugin {
    /// Load the runtime module at `path` and make an instance whose natives go through
    /// `bridge`.
    pub fn load(path: &Path, bridge: Option<NativeBridge>) -> Result<Self, Error> {
        let library = open(&path.canonicalize()?)?;
        // SAFETY: `romevi_script.h` gives these symbols these types, and `library` moves into
        // the `Plugin`, which outlives every use of the pointers.
        let entries = unsafe { Entries::find(&library) }?;
        let handle = entries.instance(bridge).ok_or(Error::Abi)?;
        Ok(Self {
            handle,
            request: entries.submit,
            read: entries.read,
            destroy: entries.destroy,
            _library: library,
        })
    }

    /// Give the runtime an in-game function of `resource`, which is in Pluto's compatible mode
    /// or not.
    pub fn define(
        &mut self,
        resource: &str,
        function: &Function,
        compatible: bool,
    ) -> Result<Output, Error> {
        self.exchange(&Request::Define {
            resource,
            function,
            compatible,
        })
    }

    pub fn forget(&mut self, resource: &str) -> Result<Output, Error> {
        self.exchange(&Request::Forget { resource })
    }

    pub fn run(
        &mut self,
        resource: &str,
        task: u64,
        function: &str,
        args: &[serde_json::Value],
    ) -> Result<Output, Error> {
        self.exchange(&Request::Run {
            resource,
            task,
            function,
            args,
        })
    }

    pub fn send(
        &mut self,
        resource: &str,
        task: u64,
        data: &serde_json::Value,
    ) -> Result<Output, Error> {
        self.exchange(&Request::Send {
            resource,
            task,
            data,
        })
    }

    pub fn cancel(&mut self, resource: &str, task: u64) -> Result<Output, Error> {
        self.exchange(&Request::Cancel { resource, task })
    }

    /// One frame, `now` after the runtime was loaded, with the keys of the frame and the
    /// server's clock as scripts read it (`Timer.ServerNow`; none before the first view).
    pub fn frame(
        &mut self,
        now: std::time::Duration,
        keys: &Keys,
        server_clock: Option<u32>,
    ) -> Result<Output, Error> {
        let milliseconds = u64::try_from(now.as_millis()).map_err(|_| Error::Abi)?;
        self.exchange(&Request::Frame {
            milliseconds,
            server_clock,
            keys,
        })
    }

    pub fn callback(&mut self, callback: &Callback) -> Result<Output, Error> {
        self.exchange(&Request::Callback {
            resource: &callback.resource,
            name: &callback.name,
            id: callback.id,
            body: &callback.body,
        })
    }

    /// Send one request and read its reply.
    fn exchange(&mut self, request: &Request) -> Result<Output, Error> {
        let bytes = serde_json::to_vec(request)?;
        if bytes.len() > MAX_REQUEST {
            return Err(Error::Abi);
        }
        // SAFETY: the module is ABI-checked and loaded while `self` lives; `bytes` is owned
        // and live for the call; `&mut self` makes this the only call on the handle.
        let status = unsafe { (self.request)(self.handle, bytes.as_ptr(), bytes.len()) };
        if status < 0 {
            return Err(Error::Abi);
        }
        // SAFETY: as above; a null buffer only asks the reply's length.
        let length = unsafe { (self.read)(self.handle, std::ptr::null_mut(), 0) };
        if length == 0 || length > MAX_REPLY {
            return Err(Error::Abi);
        }
        let mut reply = vec![0u8; length];
        // SAFETY: as above; `reply` is owned, live, and `length` bytes long.
        let written = unsafe { (self.read)(self.handle, reply.as_mut_ptr(), reply.len()) };
        if written != length {
            return Err(Error::Abi);
        }
        let output: Output = serde_json::from_slice(&reply)?;
        if status > 0 {
            return Err(Error::Runtime(output.errors.join("\n")));
        }
        Ok(output)
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        // SAFETY: the module is still loaded (it is unloaded after this, with the fields), and
        // the handle is not used again.
        unsafe { (self.destroy)(self.handle) };
    }
}

#[cfg(test)]
mod bridge_pins;

#[cfg(test)]
mod tests {
    use super::*;

    fn json(request: &Request) -> String {
        serde_json::to_string(request).unwrap()
    }

    #[test]
    fn each_request_is_the_json_the_runtime_reads() {
        let function = Function {
            hash: "h".into(),
            source: "function() end".into(),
            file: "hud/server.lua".into(),
            line: 2,
            names: Vec::new(),
        };
        let defined = json(&Request::Define {
            resource: "hud",
            function: &function,
            compatible: true,
        });
        let expected = serde_json::json!({
            "op": "define", "resource": "hud", "function": function, "compatible": true
        });
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&defined).unwrap(),
            expected
        );
        assert!(defined.starts_with(r#"{"op":"define","resource":"hud","function":{"#));
        assert_eq!(
            json(&Request::Forget { resource: "hud" }),
            r#"{"op":"forget","resource":"hud"}"#
        );
        assert_eq!(
            json(&Request::Run {
                resource: "hud",
                task: 7,
                function: "abc",
                args: &[serde_json::json!(1)],
            }),
            r#"{"op":"run","resource":"hud","task":7,"function":"abc","args":[1]}"#
        );
        assert_eq!(
            json(&Request::Send {
                resource: "hud",
                task: 3,
                data: &serde_json::json!({"a": true}),
            }),
            r#"{"op":"send","resource":"hud","task":3,"data":{"a":true}}"#
        );
        assert_eq!(
            json(&Request::Cancel {
                resource: "hud",
                task: 3,
            }),
            r#"{"op":"cancel","resource":"hud","task":3}"#
        );
        let keys = Keys::default();
        let frame = json(&Request::Frame {
            milliseconds: 16,
            server_clock: None,
            keys: &keys,
        });
        assert!(
            frame.starts_with(r#"{"op":"frame","milliseconds":16,"keys":{"#),
            "{frame}"
        );
        let frame = json(&Request::Frame {
            milliseconds: 16,
            server_clock: Some(4_000),
            keys: &keys,
        });
        assert!(
            frame.starts_with(r#"{"op":"frame","milliseconds":16,"server_clock":4000,"keys":{"#),
            "{frame}"
        );
        assert_eq!(
            json(&Request::Callback {
                resource: "hud",
                name: "pick",
                id: 5,
                body: &serde_json::json!({}),
            }),
            r#"{"op":"callback","resource":"hud","name":"pick","id":5,"body":{}}"#
        );
    }

    #[test]
    fn errors_say_what_went_wrong() {
        assert_eq!(
            Error::Abi.to_string(),
            "runtime DLL ABI mismatch or invalid reply"
        );
        assert_eq!(
            Error::Runtime("x".into()).to_string(),
            "runtime command failed: x"
        );
        assert_eq!(Error::Encoding.to_string(), "resource files must be UTF-8");
        let missing = Plugin::load(Path::new("no/such/runtime.dll"), None);
        assert!(matches!(missing, Err(Error::Io(_))));
    }
}

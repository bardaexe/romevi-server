// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Loads a trusted local runtime module, for the in-game functions servers send; Lua resources
//! never choose DLL paths.
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize};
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

/// The game's callback for natives (`RomeviNativeBridge`): operation, hash, input, input
/// length, output, output capacity; the bytes written, negative on refusal.
pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;

/// The largest request sent to the runtime.
const MAX_REQUEST: usize = 64 * 1024 * 1024;
/// The largest reply taken from it.
const MAX_REPLY: usize = 1024 * 1024;

type AbiVersion = unsafe extern "C" fn() -> u32;
type Create = unsafe extern "C" fn(Option<NativeBridge>) -> u64;
type Submit = unsafe extern "C" fn(u64, *const u8, usize) -> i32;
type Read = unsafe extern "C" fn(u64, *mut u8, usize) -> usize;
type Destroy = unsafe extern "C" fn(u64);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] libloading::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("runtime DLL ABI mismatch or invalid reply")]
    Abi,
    #[error("runtime command failed: {0}")]
    Runtime(String),
    #[error("resource files must be UTF-8")]
    Encoding,
}

/// One request to the runtime.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request<'a> {
    Define {
        resource: &'a str,
        function: &'a Function,
    },
    Forget {
        resource: &'a str,
    },
    Run {
        resource: &'a str,
        task: u64,
        function: &'a str,
        args: &'a [serde_json::Value],
    },
    Send {
        resource: &'a str,
        task: u64,
        data: &'a serde_json::Value,
    },
    Cancel {
        resource: &'a str,
        task: u64,
    },
    Frame {
        milliseconds: u64,
        keys: &'a Keys,
    },
    Callback {
        resource: &'a str,
        name: &'a str,
        id: u64,
        body: &'a serde_json::Value,
    },
}

/// A page's call that code in the game took (`Nui.OnCallback` in an in-game function).
#[derive(Clone, Debug, PartialEq)]
pub struct Callback {
    pub resource: String,
    pub name: String,
    pub id: u64,
    pub body: serde_json::Value,
}

/// `print` in an in-game function.
#[derive(Clone, Debug, Deserialize)]
pub struct Log {
    pub resource: String,
    pub message: String,
}

/// What the runtime answered one request with.
#[derive(Debug, Deserialize)]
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
/// One instance of the runtime in a loaded module. Calls take `&mut self`: one at a time.
pub struct Plugin {
    handle: u64,
    request: Submit,
    read: Read,
    destroy: Destroy,
    /// Unloaded only after `destroy` ran (fields drop after `Drop::drop`).
    _library: libloading::Library,
}

/// Map the runtime module at `path` into the process.
fn open(path: &Path) -> Result<libloading::Library, Error> {
    // SAFETY: the trusted-module boundary. The owner selects a trusted local module (never one
    // a server sent), and its ABI version is checked next, before anything else of it is used.
    let library = unsafe { libloading::Library::new(path) };
    library.map_err(Error::Library)
}

/// The five C entry points of a runtime module, copied out of its symbol table.
struct Entries {
    abi_version: AbiVersion,
    create: Create,
    submit: Submit,
    read: Read,
    destroy: Destroy,
}

impl Entries {
    /// Look each entry point up by its C name; the first one missing fails them all.
    ///
    /// # Safety
    /// Each symbol must have the type `romevi_script.h` declares, and `library` must stay
    /// loaded for as long as the pointers are used.
    unsafe fn find(library: &libloading::Library) -> Result<Self, libloading::Error> {
        /// # Safety
        /// As for [`Entries::find`], for the one symbol `name`.
        unsafe fn pointer<T: Copy>(
            library: &libloading::Library,
            name: &[u8],
        ) -> Result<T, libloading::Error> {
            // SAFETY: the caller vouches for the symbol's type and the library's lifetime.
            unsafe { library.get::<T>(name) }.map(|symbol| *symbol)
        }
        // SAFETY: the caller's guarantees cover each of the five.
        unsafe {
            Ok(Self {
                abi_version: pointer(library, b"romevi_script_abi_version\0")?,
                create: pointer(library, b"romevi_script_create\0")?,
                submit: pointer(library, b"romevi_script_request\0")?,
                read: pointer(library, b"romevi_script_read\0")?,
                destroy: pointer(library, b"romevi_script_destroy\0")?,
            })
        }
    }

    /// A new instance whose natives go through `bridge`: none when the module speaks another
    /// ABI than [`ABI_VERSION`] or refuses to make one (handle 0).
    fn instance(&self, bridge: Option<NativeBridge>) -> Option<u64> {
        // SAFETY: an entry point of the loaded module that takes nothing.
        let version = unsafe { (self.abi_version)() };
        if version != ABI_VERSION {
            return None;
        }
        // SAFETY: the module speaks this ABI; the bridge is the host's own callback, or none.
        Some(unsafe { (self.create)(bridge) }).filter(|&handle| handle != 0)
    }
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

    pub fn define(&mut self, resource: &str, function: &Function) -> Result<Output, Error> {
        self.exchange(&Request::Define { resource, function })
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

    /// One frame, `now` after the runtime was loaded, with the keys of the frame.
    pub fn frame(&mut self, now: std::time::Duration, keys: &Keys) -> Result<Output, Error> {
        let milliseconds = u64::try_from(now.as_millis()).map_err(|_| Error::Abi)?;
        self.exchange(&Request::Frame { milliseconds, keys })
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
        });
        let expected = serde_json::json!({"op": "define", "resource": "hud", "function": function});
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
            keys: &keys,
        });
        assert!(
            frame.starts_with(r#"{"op":"frame","milliseconds":16,"keys":{"#),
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

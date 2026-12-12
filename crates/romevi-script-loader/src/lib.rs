//! Loads a trusted local runtime module; Lua resources never choose DLL paths.
use romevi_session::packet::{Function, Keys, Page, ToServer};
use romevi_session::resource::{Event, cache::CachedResource};
use serde::{Deserialize, Serialize};
use std::{marker::PhantomData, path::Path, rc::Rc};
pub mod functions;
pub mod host;

/// The runtime module's ABI this host speaks (`romevi_script.h`).
pub const ABI_VERSION: u32 = 2;

pub type NativeBridge = unsafe extern "C" fn(u32, u64, *const u8, usize, *mut u8, usize) -> isize;
type Create = extern "C" fn(Option<NativeBridge>) -> u64;
type Submit = unsafe extern "C" fn(u64, *const u8, usize) -> i32;
type Read = unsafe extern "C" fn(u64, *mut u8, usize) -> usize;
type Destroy = extern "C" fn(u64);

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

#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request<'a> {
    Start {
        name: &'a str,
        files: std::collections::BTreeMap<&'a str, &'a str>,
    },
    Stop {
        name: &'a str,
    },
    Event {
        name: &'a str,
        args: &'a [serde_json::Value],
    },
    Tick {
        milliseconds: u64,
    },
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

/// A page's call that code in the game took (`RegisterNUICallback` there).
#[derive(Clone, Debug, PartialEq)]
pub struct Callback {
    pub resource: String,
    pub name: String,
    pub id: u64,
    pub body: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Action {
    Log { resource: String, message: String },
    Server(Event),
    Client { target: i64, event: Event },
    Local(Event),
    Drop { player: u64, reason: String },
    Teleport { player: u64, coords: [f32; 3] },
}

#[derive(Debug, Deserialize)]
pub struct Output {
    pub events: Vec<Action>,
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

pub struct Plugin {
    handle: u64,
    submit: Submit,
    read: Read,
    destroy: Destroy,
    // Keep every function pointer alive until after destroy. The VM stays on
    // its creating thread, even when the hosting network/game objects are Send.
    _library: libloading::Library,
    _thread: PhantomData<Rc<()>>,
}

impl Plugin {
    /// Load the owner's trusted, locally built runtime, never a downloaded file.
    /// A native callback must uphold the C header contract for this instance's life.
    pub fn load(path: &Path, bridge: Option<NativeBridge>) -> Result<Self, Error> {
        let path = path.canonicalize()?;
        // SAFETY: this API is an explicit native-plugin boundary. The owner selects
        // a trusted local module. The bundled ABI and signatures are checked below.
        let library = unsafe { libloading::Library::new(path)? };
        // SAFETY: names/signatures are defined by romevi_script.h ABI 2. Symbols
        // remain live because this object owns the Library until after destroy.
        let (version, create, submit, read, destroy) = unsafe {
            (
                *library.get::<extern "C" fn() -> u32>(b"romevi_script_abi_version\0")?,
                *library.get::<Create>(b"romevi_script_create\0")?,
                *library.get::<Submit>(b"romevi_script_request\0")?,
                *library.get::<Read>(b"romevi_script_read\0")?,
                *library.get::<Destroy>(b"romevi_script_destroy\0")?,
            )
        };
        if version() != ABI_VERSION {
            return Err(Error::Abi);
        }
        let handle = create(bridge);
        if handle == 0 {
            return Err(Error::Abi);
        }
        Ok(Self {
            handle,
            submit,
            read,
            destroy,
            _library: library,
            _thread: PhantomData,
        })
    }

    pub fn start(&mut self, bundle: &CachedResource) -> Result<Output, Error> {
        let files = bundle
            .files
            .iter()
            .map(|(p, b)| {
                std::str::from_utf8(b)
                    .map(|text| (p.as_str(), text))
                    .map_err(|_| Error::Encoding)
            })
            .collect::<Result<_, _>>()?;
        self.request(&Request::Start {
            name: &bundle.info.name,
            files,
        })
    }
    pub fn stop(&mut self, name: &str) -> Result<Output, Error> {
        self.request(&Request::Stop { name })
    }
    pub fn event(&mut self, event: &Event) -> Result<Output, Error> {
        self.request(&Request::Event {
            name: &event.name,
            args: &event.args,
        })
    }
    pub fn tick(&mut self, now: std::time::Duration) -> Result<Output, Error> {
        let milliseconds = u64::try_from(now.as_millis()).map_err(|_| Error::Abi)?;
        self.request(&Request::Tick { milliseconds })
    }
    pub fn define(&mut self, resource: &str, function: &Function) -> Result<Output, Error> {
        self.request(&Request::Define { resource, function })
    }
    pub fn forget(&mut self, resource: &str) -> Result<Output, Error> {
        self.request(&Request::Forget { resource })
    }
    pub fn run(
        &mut self,
        resource: &str,
        task: u64,
        function: &str,
        args: &[serde_json::Value],
    ) -> Result<Output, Error> {
        self.request(&Request::Run {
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
        self.request(&Request::Send {
            resource,
            task,
            data,
        })
    }
    pub fn cancel(&mut self, resource: &str, task: u64) -> Result<Output, Error> {
        self.request(&Request::Cancel { resource, task })
    }
    pub fn frame(&mut self, now: std::time::Duration, keys: &Keys) -> Result<Output, Error> {
        let milliseconds = u64::try_from(now.as_millis()).map_err(|_| Error::Abi)?;
        self.request(&Request::Frame { milliseconds, keys })
    }
    pub fn callback(&mut self, callback: &Callback) -> Result<Output, Error> {
        self.request(&Request::Callback {
            resource: &callback.resource,
            name: &callback.name,
            id: callback.id,
            body: &callback.body,
        })
    }

    fn request(&mut self, request: &Request<'_>) -> Result<Output, Error> {
        let input = serde_json::to_vec(request)?;
        if input.len() > 64 * 1024 * 1024 {
            return Err(Error::Abi);
        }
        // SAFETY: the live ABI-checked module borrows this initialized input for
        // this call; Plugin cannot move between threads and keeps its handle alive.
        let status = unsafe { (self.submit)(self.handle, input.as_ptr(), input.len()) };
        if status < 0 {
            return Err(Error::Abi);
        }
        // SAFETY: a null buffer queries length without writing, per the ABI.
        let length = unsafe { (self.read)(self.handle, std::ptr::null_mut(), 0) };
        if length == 0 || length > 1024 * 1024 {
            return Err(Error::Abi);
        }
        let mut bytes = vec![0u8; length];
        // SAFETY: the initialized, owned buffer has exactly the queried capacity.
        let written = unsafe { (self.read)(self.handle, bytes.as_mut_ptr(), bytes.len()) };
        if written != length {
            return Err(Error::Abi);
        }
        let output: Output = serde_json::from_slice(&bytes)?;
        if status > 0 {
            return Err(Error::Runtime(output.errors.join("\n")));
        }
        Ok(output)
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        (self.destroy)(self.handle);
    }
}

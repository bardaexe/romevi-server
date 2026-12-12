//! Loads a trusted local runtime module; Lua resources never choose DLL paths.
use romevi_session::resource::{Event, cache::CachedResource};
use serde::{Deserialize, Serialize};
use std::{marker::PhantomData, path::Path, rc::Rc};
pub mod host;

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
        // SAFETY: names/signatures are defined by romevi_script.h ABI 1. Symbols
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
        if version() != 1 {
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
        // SAFETY: a null buffer queries length without writing, per ABI 1.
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

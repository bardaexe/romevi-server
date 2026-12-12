//! Stable C ABI around the client Lua VMs: legacy client scripts, and in-game functions. No
//! server dependency or network access.
use romevi_script::{Outbound, Runtime, Side, ingame::Runner};
use romevi_session::packet::{Function, Keys, Page, ToServer};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    thread::ThreadId,
};
mod native;
pub use native::NativeBridge;

/// 2: in-game functions (`define` to `frame`), page callbacks, and `pages`/`packets` out.
pub const ABI_VERSION: u32 = 2;
const MAX_PACKET: usize = 64 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);
static INSTANCES: OnceLock<Mutex<BTreeMap<u64, Instance>>> = OnceLock::new();

struct Instance {
    runtime: Runtime,
    functions: Runner,
    /// Legacy resources stopped since the last reply.
    released: Vec<Page>,
    owner: ThreadId,
    output: Vec<u8>,
    game: Option<Arc<dyn romevi_script::Game>>,
    total_bytes: usize,
    sizes: BTreeMap<String, usize>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Start {
        name: String,
        files: BTreeMap<String, String>,
    },
    Stop {
        name: String,
    },
    Event {
        name: String,
        args: Vec<serde_json::Value>,
    },
    Tick {
        milliseconds: u64,
    },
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

#[derive(Serialize, Default)]
struct Output {
    events: Vec<Outbound>,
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
            runtime: Runtime::new(Side::Client),
            functions: Runner::new(
                bridge
                    .map(|bridge| Arc::new(native::Bridge(bridge)) as Arc<dyn romevi_script::Game>),
            ),
            released: Vec::new(),
            owner: std::thread::current().id(),
            output: Vec::new(),
            game: bridge
                .map(|bridge| Arc::new(native::Bridge(bridge)) as Arc<dyn romevi_script::Game>),
            total_bytes: 0,
            sizes: BTreeMap::new(),
        },
    );
    id
}

/// Submit UTF-8 JSON. Status 0 = success, 1 = command error, -1 = invalid call.
/// # Safety
/// `data` must point to `length` readable bytes for this call. Calls for a handle
/// stay on its creating thread; the host callback must not re-enter this DLL.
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
    if instance.owner != std::thread::current().id() {
        return -1;
    }
    let result = serde_json::from_slice::<Request>(data)
        .map_err(|e| e.to_string())
        .and_then(|request| instance.apply(request));
    let mut output = Output::default();
    for _ in 0..16 {
        let pending = instance.runtime.drain();
        if pending.is_empty() {
            break;
        }
        for action in pending {
            match action {
                Outbound::Local(event) => instance.runtime.dispatch(&event, None),
                // What a legacy script does with its own page, here in the game.
                Outbound::NuiMessage { resource, data, .. } => {
                    output.pages.push(Page::Message { resource, data })
                }
                Outbound::NuiFocus {
                    resource,
                    focus,
                    cursor,
                    ..
                } => output.pages.push(Page::Focus {
                    resource,
                    focus,
                    cursor,
                }),
                Outbound::NuiReply {
                    id, status, body, ..
                } => output.pages.push(Page::Reply { id, status, body }),
                Outbound::NuiCallback { resource, name } => {
                    output.pages.push(Page::Callback { resource, name })
                }
                other @ (Outbound::Log { .. }
                | Outbound::Server(_)
                | Outbound::Client { .. }
                | Outbound::Drop { .. }
                | Outbound::Teleport { .. }) => output.events.push(other),
                _ => {}
            }
        }
    }
    output.errors = instance.runtime.errors.drain(..).collect();
    output.pages.append(&mut instance.released);
    let turn = instance.functions.take();
    output.packets = turn.packets;
    output.pages.extend(turn.pages);
    output.errors.extend(turn.errors);
    output.events.extend(
        turn.logs
            .into_iter()
            .map(|(resource, message)| Outbound::Log { resource, message }),
    );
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
    if instance.owner != std::thread::current().id() {
        return 0;
    }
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
    if let Ok(mut instances) = instances().lock()
        && instances
            .get(&handle)
            .is_some_and(|i| i.owner == std::thread::current().id())
    {
        instances.remove(&handle);
    }
}

impl Instance {
    fn apply(&mut self, request: Request) -> Result<(), String> {
        use romevi_session::resource::{
            self,
            cache::{CachedResource, version_hash},
        };
        match request {
            Request::Start { name, files } => {
                resource::validate_name(&name).map_err(|e| e.to_string())?;
                if files.len() > resource::MAX_FILES || self.sizes.len() >= resource::MAX_RESOURCES
                {
                    return Err("resource count limit".into());
                }
                let size: usize = files.values().map(String::len).sum();
                if self.total_bytes + size > resource::MAX_DOWNLOAD
                    || files.values().any(|b| b.len() > resource::MAX_FILE)
                {
                    return Err("resource size limit".into());
                }
                for path in files.keys() {
                    resource::validate_path(path).map_err(|e| e.to_string())?;
                }
                let files = files
                    .into_iter()
                    .map(|(p, b)| (p, b.into_bytes()))
                    .collect();
                let bundle = CachedResource {
                    info: resource::ResourceInfo {
                        name: name.clone(),
                        version_hash: version_hash(&files),
                    },
                    files,
                };
                self.runtime
                    .start(&bundle, self.game.clone())
                    .map_err(|e| e.to_string())?;
                self.total_bytes += size;
                self.sizes.insert(name, size);
                Ok(())
            }
            Request::Stop { name } => {
                self.runtime.stop(&name).map_err(|e| e.to_string())?;
                self.total_bytes = self
                    .total_bytes
                    .saturating_sub(self.sizes.remove(&name).unwrap_or(0));
                // Its page's callbacks are the server's again.
                self.released.push(Page::Release { resource: name });
                Ok(())
            }
            Request::Event { name, args } => {
                let event = resource::Event::new(&name, args).map_err(|e| e.to_string())?;
                self.runtime.dispatch(&event, Some(0));
                Ok(())
            }
            Request::Tick { milliseconds } => {
                self.runtime.tick(
                    std::time::Duration::from_millis(milliseconds),
                    std::time::Duration::from_millis(2),
                );
                Ok(())
            }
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
                if self.functions.takes(&resource, &name) {
                    self.functions.callback(&resource, &name, id, &body);
                } else {
                    self.runtime.nui_callback(&resource, &name, (0, id), &body);
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests;

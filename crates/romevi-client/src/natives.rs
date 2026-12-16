// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives the server runs in this game.
//!
//! The server names a native by its hash with its arguments (`ToClient::Native`). The session
//! thread queues the call; the framework's tick runs the queue once per frame, inside the
//! framework's script scope, and what each native gave goes back with the next `PUSH`. Each call
//! is written to `framework.log` with what it gave (`Trace`).
//!
//! The game ticks its scripts, and so the framework, on whichever of its worker threads is
//! free, so one frame's tick may run on another OS thread than the last. What lasts from frame to
//! frame is the process's, not a thread's; the ticks never overlap (`attach::TICK`).
//!
//! Nothing the server sends is taken on trust: the native must be in this build's table
//! (`romevi_session::natives`), not refused there, its handler must identify itself in the
//! running game, and every argument must be of the kind its parameter takes. No argument is
//! ever an address the server chose: a pointer parameter gets a string or a buffer made here,
//! in the call's own memory, and a number for a one-cell `int`, `Any` or handle is 32 bits
//! that may not point into memory in use (`romevi_game::memory`).
//!
//! Every call, the server's, the Lua scripts' and the framework's own, is laid out in one
//! fixed arena for the game ([`Scratch`] over a `romevi_game::memory::Arena`, [`MEMORY`]),
//! emptied after each. If it ever runs out anyway, the game ends ([`crate::platform::fatal`]) rather
//! than drop calls.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Mutex, TryLockError};
use std::time::Instant;

use romevi_game::image::Image;
use romevi_session::natives::{self, Call, Failure, SCRATCH_BYTES, Scratch};
use romevi_session::packet::ToServer;
use serde_json::Value;

/// Calls kept for the next frames; more are refused.
const QUEUED: usize = 2048;
/// Calls run in one frame.
const PER_FRAME: usize = 256;
/// Answers kept for the session thread.
const ANSWERS: usize = 4096;

/// Who asked, when a server does not say (one from before resources were named).
const SERVER: &str = "a resource of the server";
/// The framework's own calls.
pub(crate) const FRAMEWORK: &str = "ROME VI";

struct Request {
    id: u64,
    name: String,
    args: Vec<Value>,
    resource: Option<String>,
}

static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
static ANSWERED: Mutex<VecDeque<ToServer>> = Mutex::new(VecDeque::new());

fn answer(id: u64, outcome: Result<Vec<Value>, String>) {
    // `id` 0: the server wants no answer.
    if id == 0 {
        if let Err(error) = outcome {
            tracing::debug!("a native the server ran was refused: {error}");
        }
        return;
    }
    let (error, results) = match outcome {
        Ok(results) => (None, results),
        Err(error) => (Some(error), Vec::new()),
    };
    if let Ok(mut answered) = ANSWERED.lock()
        && answered.len() < ANSWERS
    {
        answered.push_back(ToServer::NativeResult { id, error, results });
    }
}

/// From the session thread: the server asks for a native, for one of its resources.
pub fn request(id: u64, name: String, args: Vec<Value>, resource: Option<String>) {
    let Ok(mut queue) = QUEUE.lock() else { return };
    if queue.len() >= QUEUED {
        drop(queue);
        answer(id, Err("the game has too many natives to run".into()));
        return;
    }
    queue.push_back(Request {
        id,
        name,
        args,
        resource,
    });
}

/// For the session thread: what the natives run since the last call gave.
pub fn answers() -> Vec<ToServer> {
    ANSWERED
        .lock()
        .map(|mut answered| answered.drain(..).collect())
        .unwrap_or_default()
}

/// Put back answers that could not be sent yet, oldest first.
pub fn unsent(answers: Vec<ToServer>) {
    if let Ok(mut answered) = ANSWERED.lock() {
        for answer in answers.into_iter().rev() {
            answered.push_front(answer);
        }
    }
}

/// The session ended: what was asked of this game by that server is void.
pub fn clear() {
    if let Ok(mut queue) = QUEUE.lock() {
        queue.clear();
    }
    if let Ok(mut answered) = ANSWERED.lock() {
        answered.clear();
    }
}

/// The memory natives are called with: the arena, and the scratch laid over it. The scratch
/// goes first, so it is dropped before the memory under it.
struct Memory {
    scratch: Scratch,
    _arena: romevi_game::memory::Arena,
}

// SAFETY: the arena's pages and the scratch over them belong to this value alone (nothing else
// keeps a pointer into them between calls: a call's pointers live for that call only), and the
// value is only reached under `MEMORY`'s lock. Which OS thread holds the lock does not matter.
unsafe impl Send for Memory {}

/// Made on the first call: one arena for the game, whichever thread ticks.
static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);
/// Resource names leaked for [`RUNNING`], once each.
static RUNNING_NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

thread_local! {
    /// Whose native runs now on this thread, for [`native_fault`], which runs on the thread
    /// whose call faulted.
    static RUNNING: RefCell<&'static str> = const { RefCell::new(FRAMEWORK) };
    /// The call in the game now on this thread, for [`native_fault`]: the native and its wire
    /// arguments, set by [`execute`] around the call only (both live on its frame for that long).
    static CALLING: Cell<Option<(*const natives::Native, *const [Value])>> = const { Cell::new(None) };
}

/// The leaked name of `resource`, the same each time.
fn running_name(resource: &str) -> &'static str {
    let mut names = RUNNING_NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match names.iter().find(|name| **name == resource) {
        Some(name) => name,
        None => {
            let name: &'static str = Box::leak(resource.to_owned().into_boxed_str());
            names.push(name);
            name
        }
    }
}

/// Run `body` with the game's call memory, made on the first call. A call made inside another
/// (on the thread that holds it) is refused rather than waited for.
fn with_memory<T>(
    memory: &Mutex<Option<Memory>>,
    native: &natives::Native,
    resource: &str,
    body: impl FnOnce(&mut Memory) -> Result<T, Failed>,
) -> Result<T, Failed> {
    let mut memory = match memory.try_lock() {
        Ok(memory) => memory,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => {
            return Err(Failed::Refused(format!(
                "{}: a native cannot run inside another",
                native.name
            )));
        }
    };
    if memory.is_none() {
        let arena = romevi_game::memory::Arena::new(SCRATCH_BYTES)
            .map_err(|error| ending(resource, native, error))?;
        // SAFETY: the arena is page-aligned, readable and writable for its size, and used by
        // nothing else; the scratch is dropped before it (`Memory`).
        let scratch = unsafe { Scratch::over(arena.base(), arena.size()) };
        tracing::info!(
            "native calls are laid out in {} bytes at {:p}, before a guard page",
            arena.size(),
            arena.base()
        );
        *memory = Some(Memory {
            scratch,
            _arena: arena,
        });
    }
    match memory.as_mut() {
        Some(memory) => body(memory),
        None => Err(Failed::Refused("no memory for natives".into())),
    }
}

/// Whose natives the framework runs now; the framework's own outside [`execute`].
fn running() -> String {
    RUNNING.with(|running| running.borrow().to_string())
}

/// A native faulted (`romevi_game::natives::on_fault`): it may hold the game's native lock, and
/// then no native, the game's own included, could run again and the game would freeze. So the
/// game ends at once, naming the resource, the native and its arguments. The lock is not let go:
/// what the native was doing is half done.
pub(crate) fn native_fault(
    id: Option<u64>,
    fault: romevi_game::guard::Fault,
    held: romevi_game::lock::Held,
) -> ! {
    // SAFETY: `CALLING` is set only by `execute`, around the call this fault ends, whose frame
    // (the native and the arguments) is still on the stack below this one.
    let call = CALLING
        .with(Cell::get)
        .map(|(native, args)| unsafe { described(&*native, &*args) });
    crate::platform::fatal::end(fault_ending(&running(), id, call, fault, held))
}

/// The longest argument list a fault's message shows, in characters.
const CALL_CHARS: usize = 600;
/// The longest string argument shown.
const TEXT_CHARS: usize = 48;

/// `NAME(name = value, …)`: a native and its wire arguments, for the log. Big numbers are shown
/// in hex too (a 64-bit item, a key).
fn described(native: &natives::Native, args: &[Value]) -> String {
    let value = |value: &Value| match value {
        Value::Number(number) => match number.as_i64() {
            Some(whole) if whole.unsigned_abs() > 0xFFFF => {
                format!("{number} ({:#X})", whole as u64)
            }
            _ => number.to_string(),
        },
        Value::String(text) if text.chars().count() > TEXT_CHARS => {
            format!("{:?}…", text.chars().take(TEXT_CHARS).collect::<String>())
        }
        Value::String(text) => format!("{text:?}"),
        other => other.to_string(),
    };
    let list: Vec<String> = native
        .parameters
        .iter()
        .zip(args)
        .map(|(parameter, arg)| format!("{} = {}", parameter.name, value(arg)))
        .collect();
    let list = list.join(", ");
    let list = if list.chars().count() > CALL_CHARS {
        format!("{}…", list.chars().take(CALL_CHARS).collect::<String>())
    } else {
        list
    };
    format!("{}({list})", native.name)
}

fn fault_ending(
    resource: &str,
    id: Option<u64>,
    call: Option<String>,
    fault: romevi_game::guard::Fault,
    held: romevi_game::lock::Held,
) -> crate::platform::fatal::Ending {
    let native = match id {
        Some(id) => natives::table()
            .by_hash(id)
            .map_or_else(|| format!("{id:#018X}"), |native| native.name.to_owned()),
        None => "the game's lookup of an entity's script value".to_owned(),
    };
    let call = call.unwrap_or_else(|| format!("{native} (arguments laid out by ROME VI)"));
    let lock = match held {
        romevi_game::lock::Held::Yes => "it still held the game's native lock",
        romevi_game::lock::Held::No => {
            "it had let go of the game's native lock, but what it was doing is left half done"
        }
        romevi_game::lock::Held::Unknown => {
            "whether it still held the game's native lock could not be read"
        }
    };
    crate::platform::fatal::Ending {
        reason: format!(
            "native {call}, run by {resource}, failed in the game with {fault}; {lock}. A native \
             that fails can leave the game's native lock held, and then no native (the game's \
             own too) runs again and the game freezes, so the game ends instead"
        ),
        shown: format!(
            "The game closed: {resource} called the game function {native} with values it could \
             not handle ({fault}). Going on could freeze the game. {} framework.log has the \
             details.",
            if resource == FRAMEWORK {
                "Please send a problem report."
            } else {
                "Tell the server's owner."
            }
        ),
        resource: resource.to_owned(),
        native,
    }
}

/// Why a call did not give results.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The call is refused, or the native faulted: the reason, naming the native.
    Refused(String),
    /// The game's memory for natives is gone: going on would mean dropping calls.
    Fatal(crate::platform::fatal::Ending),
}

fn ending(resource: &str, native: &natives::Native, why: impl std::fmt::Display) -> Failed {
    Failed::Fatal(crate::platform::fatal::Ending {
        reason: format!(
            "ROME VI ran out of memory for natives while {resource} ran {}: {why}",
            native.name
        ),
        shown: format!(
            "The game closed: ROME VI ran out of memory for game functions while {resource} \
             ran {}. framework.log has the details.",
            native.name
        ),
        resource: resource.to_owned(),
        native: native.name.to_owned(),
    })
}

/// Lay `args` out for `native` in `scratch`, check the numbers a script gave, and hand the
/// call to `run` (the game, or a test's stand-in). The scratch is empty again afterwards,
/// whatever happened.
pub(crate) fn execute_in(
    scratch: &mut Scratch,
    resource: &str,
    native: &natives::Native,
    args: &[Value],
    run: impl FnOnce(&mut Call) -> Result<(), String>,
) -> Result<Vec<Value>, Failed> {
    let mut call = match natives::marshal(native, args, scratch) {
        Ok(call) => call,
        Err(Failure::Refused(why)) => return Err(Failed::Refused(why)),
        Err(Failure::Exhausted(exhausted)) => return Err(ending(resource, native, exhausted)),
    };
    // A script's number is never an address: below 4 GiB nothing is mapped that the
    // framework did not hold empty, and a number pointing into what was there before is
    // refused here.
    for (index, number) in call.numbers() {
        if let Err(in_use) = romevi_game::memory::check(number) {
            let parameter = &native.parameters[index];
            return Err(Failed::Refused(format!(
                "{}: argument {} (`{} {}`) from {resource} is refused: {in_use}, and a number \
                 given to a native may not be an address",
                native.name,
                index + 1,
                parameter.written,
                parameter.name
            )));
        }
    }
    run(&mut call).map_err(Failed::Refused)?;
    Ok(call.results())
}

/// Run `native` for `resource` now: checked, laid out in the call memory, called in the game.
/// If the memory for natives runs out, the game ends here ([`crate::platform::fatal::end`]).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn execute(
    image: &Image,
    resource: &str,
    native: &natives::Native,
    args: &[Value],
) -> Result<Vec<Value>, String> {
    // Leaked once per resource name: few, and kept for the game's life.
    let name = running_name(resource);
    let previous = RUNNING.with(|running| running.replace(name));
    let outcome = with_memory(&MEMORY, native, resource, |memory| {
        execute_in(&mut memory.scratch, resource, native, args, |call| {
            let (cells, count, results) = call.buffers();
            // Named if the native faults (`native_fault`); `native` and `args` outlive the call.
            let outer = CALLING.with(|calling| {
                calling.replace(Some((std::ptr::from_ref(native), std::ptr::from_ref(args))))
            });
            // SAFETY: the caller's promise for the thread and scope. The cells are laid out
            // by `marshal` for this native's parameters, its pointers point into the call's
            // scratch, and the call lives until after the results are read.
            let outcome = unsafe {
                romevi_game::natives::invoke(
                    image,
                    native.hash,
                    native.offset,
                    cells,
                    count,
                    results,
                )
            };
            CALLING.with(|calling| calling.set(outer));
            outcome.map_err(|refused| faulted(native, refused))
        })
    });
    RUNNING.with(|running| *running.borrow_mut() = previous);
    match outcome {
        Ok(results) => Ok(results),
        Err(Failed::Refused(why)) => Err(why),
        Err(Failed::Fatal(ending)) => crate::platform::fatal::end(ending),
    }
}

/// Run one native now, checked like the ones the server sends.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn run(image: &Image, name: &str, args: &[Value]) -> Result<Vec<Value>, String> {
    let native = natives::table()
        .find(name)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    // The framework's own calls are written as a script writes them: arguments left off
    // the end are zero.
    let wire = natives::prepare(native, args)?;
    // SAFETY: the caller's promise.
    unsafe { execute(image, FRAMEWORK, native, &wire) }
}

/// Why the game did not run `native`, for the server; a fault is logged here too (one reaches
/// here only when no fault handler is set: the handler ends the game first).
pub(crate) fn faulted(native: &natives::Native, refused: romevi_game::natives::Refused) -> String {
    if let romevi_game::natives::Refused::Faulted(fault, held) = refused {
        tracing::error!(
            "native {} failed with {fault} (lock: {held:?})",
            native.name
        );
    }
    format!("{}: {refused}", native.name)
}

/// Check the game's native lock once, on the thread natives run on, before the first of them
/// (`romevi_game::lock::check`): whether what is read of it after a fault can be believed.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn check_lock(image: &Image) {
    static CHECKED: std::sync::Once = std::sync::Once::new();
    CHECKED.call_once(|| {
        // SAFETY: as above. What it found is logged, and kept for the lock's reading.
        let _ = unsafe { romevi_game::lock::check(image) };
    });
}

/// Find what a request names: everything that can be refused before the call is laid out.
fn find(request: &Request) -> Result<&'static natives::Native, String> {
    natives::table()
        .find(&request.name)
        .ok_or_else(|| "this game build has no such native".to_owned())
}

/// Run the queued natives. Once per frame, from the features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub unsafe fn tick(image: &Image) {
    let batch: Vec<Request> = match QUEUE.lock() {
        Ok(mut queue) => {
            let count = queue.len().min(PER_FRAME);
            queue.drain(..count).collect()
        }
        Err(_) => return,
    };
    // SAFETY: the caller's promise for the thread and scope.
    let ped = |player| unsafe { player_ped(image, player) };
    for request in batch {
        let resource = request.resource.as_deref().unwrap_or(SERVER);
        // A shared vehicle the call names is this game's copy of it; a player, their ped here.
        let mut args = request.args.clone();
        let found = find(&request);
        let outcome = natives::resolve_handles(&mut args, shared_local, ped)
            .and_then(|()| found.clone())
            .and_then(|native| {
                // SAFETY: the caller's promise for the thread and scope.
                unsafe { execute(image, resource, native, &args) }
            });
        let call = match found {
            Ok(native) => described(native, &request.args),
            Err(_) => format!("{}(…)", request.name),
        };
        if let Some(line) = TRACE.note(Instant::now(), resource, request.id, &call, &outcome) {
            tracing::info!("{line}");
        }
        answer(request.id, outcome);
    }
}

/// The server's natives in `framework.log`: each call with who asked and what it gave, so a
/// session leaves a trace of them as of the natives its in-game functions run. At most
/// [`Trace::PER_MINUTE`] lines a minute, then one line saying how many were left out.
struct Trace {
    window: Mutex<(Option<Instant>, usize)>,
}

static TRACE: Trace = Trace {
    window: Mutex::new((None, 0)),
};

impl Trace {
    const PER_MINUTE: usize = 240;
    /// The longest results shown, in characters.
    const RESULT_CHARS: usize = 300;

    /// The line for one call at `now`, if there is room for it this minute.
    fn note(
        &self,
        now: Instant,
        resource: &str,
        id: u64,
        call: &str,
        outcome: &Result<Vec<Value>, String>,
    ) -> Option<String> {
        let mut window = self.window.lock().ok()?;
        let mut left_out = String::new();
        match window.0 {
            Some(start) if now.duration_since(start) < std::time::Duration::from_secs(60) => {}
            _ => {
                if window.1 > Self::PER_MINUTE {
                    left_out = format!(
                        " ({} more of the server's native calls in the minute before were not written here)",
                        window.1 - Self::PER_MINUTE
                    );
                }
                *window = (Some(now), 0);
            }
        }
        window.1 += 1;
        if window.1 > Self::PER_MINUTE {
            return None;
        }
        let awaited = if id == 0 { "" } else { ", awaited" };
        let gave = match outcome {
            Ok(results) => {
                let results = Value::Array(results.clone()).to_string();
                if results.chars().count() > Self::RESULT_CHARS {
                    format!(
                        "{}…",
                        results.chars().take(Self::RESULT_CHARS).collect::<String>()
                    )
                } else {
                    results
                }
            }
            Err(why) => format!("refused: {why}"),
        };
        Some(format!(
            "the server ran {call} for {resource}{awaited} -> {gave}{left_out}"
        ))
    }
}

/// The framework's own calls, by name, for one frame: what the features use to read and change
/// the game. A native that fails is logged once (by name) and reads as nothing.
pub(crate) struct Game<'a> {
    image: &'a Image,
}

/// Natives that failed already, so each is logged once.
static FAILED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn failed(name: &'static str, error: &str) {
    if let Ok(mut failed) = FAILED.lock()
        && !failed.contains(&name)
    {
        failed.push(name);
        tracing::warn!("{name} failed in this game: {error}");
    }
}

impl<'a> Game<'a> {
    /// # Safety
    /// Use it only inside the framework's script scope (from `Owner::tick`), in the
    /// framework's tick, and drop it before the scope ends.
    pub(crate) unsafe fn new(image: &'a Image) -> Self {
        Self { image }
    }

    pub(crate) fn image(&self) -> &'a Image {
        self.image
    }

    /// Run `name` with `args`; its results, or none when it failed.
    pub(crate) fn call(&self, name: &'static str, args: &[Value]) -> Option<Vec<Value>> {
        // SAFETY: `new`'s promise.
        match unsafe { run(self.image, name, args) } {
            Ok(results) => Some(results),
            Err(error) => {
                failed(name, &error);
                None
            }
        }
    }

    /// Run a native that gives nothing back; whether it ran.
    pub(crate) fn run(&self, name: &'static str, args: &[Value]) -> bool {
        self.call(name, args).is_some()
    }

    fn first(&self, name: &'static str, args: &[Value]) -> Option<Value> {
        self.call(name, args)?.into_iter().next()
    }

    pub(crate) fn bool(&self, name: &'static str, args: &[Value]) -> bool {
        self.first(name, args).and_then(|v| v.as_bool()) == Some(true)
    }

    pub(crate) fn int(&self, name: &'static str, args: &[Value]) -> Option<i64> {
        self.first(name, args)?.as_i64()
    }

    pub(crate) fn float(&self, name: &'static str, args: &[Value]) -> Option<f32> {
        let value = self.first(name, args)?.as_f64()? as f32;
        value.is_finite().then_some(value)
    }

    pub(crate) fn vector(&self, name: &'static str, args: &[Value]) -> Option<[f32; 3]> {
        vector(&self.first(name, args)?)
    }

    /// An entity a native gives (none for `null`).
    pub(crate) fn entity(&self, name: &'static str, args: &[Value]) -> Option<Value> {
        self.first(name, args).filter(Value::is_string)
    }

    /// Whether `entity` (as natives take it) names a live entity: through the game's own lookup,
    /// with no native. Check an entity the framework kept from an earlier frame before giving
    /// it to a native.
    pub(crate) fn valid(&self, entity: u128) -> bool {
        // SAFETY: `new`'s promise for the thread and scope.
        entity != 0 && unsafe { romevi_game::hooks::entity_address(self.image, entity) }.is_some()
    }

    /// The local player's ped.
    pub(crate) fn ped(&self) -> Option<Value> {
        self.entity("PLAYER_PED_ID", &[])
    }

    /// Run `name` with cells laid out by the caller: for the natives whose pointer parameter
    /// must hold a value (`DELETE_ENTITY` takes the entity to delete by its address).
    ///
    /// # Safety
    /// Every cell that is an address must point at memory that lives through the call and is
    /// large enough for what the native reads or writes there.
    pub(crate) unsafe fn raw(
        &self,
        name: &'static str,
        cells: &[u64],
    ) -> Option<[u64; romevi_game::natives::RESULT_CELLS]> {
        let native = natives::table().find(name)?;
        // SAFETY: `new`'s promise for the thread and scope; the caller's for the cells.
        match unsafe {
            romevi_game::natives::invoke_cells(self.image, native.hash, native.offset, cells)
        } {
            Ok(cells) => Some(cells),
            Err(refused) => {
                failed(name, &faulted(native, refused));
                None
            }
        }
    }

    /// Delete an entity the framework made (`DELETE_ENTITY`, which takes it by address).
    pub(crate) fn delete(&self, entity: u128) {
        // One gone already is not given to the native.
        if !self.valid(entity) {
            return;
        }
        #[repr(C, align(16))]
        struct Cell(u128);
        let mut cell = Cell(entity);
        // SAFETY: the one pointer is to `cell`, sixteen aligned bytes of the framework's own
        // (not a script's number) that live through the call.
        unsafe { self.raw("DELETE_ENTITY", &[(&raw mut cell) as u64]) };
    }
}

/// This game's entity for a shared one (a vehicle, ped or object), if it has its copy.
pub(crate) fn shared_local(id: romevi_session::entity::EntityId) -> Option<u128> {
    crate::vehicles::local(id)
        .or_else(|| crate::peds::local(id))
        .or_else(|| crate::objects::local(id))
}

/// This player's id on the server, while online.
fn me() -> Option<romevi_session::PlayerId> {
    match crate::features::session()?.status() {
        crate::session::Status::Online { player } => Some(romevi_session::PlayerId::new(player)),
        _ => None,
    }
}

/// The ped this game shows for a player: the local player's own, or another's stand-in.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn player_ped(image: &Image, player: u64) -> Option<u128> {
    let id = romevi_session::PlayerId::new(player);
    if Some(id) == me() {
        // SAFETY: the caller's promise.
        let ped = unsafe { run(image, "PLAYER_PED_ID", &[]) }.ok()?;
        let guid = ped.first()?.as_str()?;
        return u128::from_str_radix(guid, 16)
            .ok()
            .filter(|guid| *guid != 0);
    }
    crate::others::stand_in(id)
}

/// The API objects among an in-game function's arguments become this game's handles for them,
/// or nothing when it does not have them (`romevi_session::natives::resolve_arguments`).
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), in the framework's tick.
pub(crate) unsafe fn arrive(image: &Image, args: &mut [Value]) {
    // SAFETY: the caller's promise.
    natives::resolve_arguments(args, &shared_local, &|player| unsafe {
        player_ped(image, player)
    });
}

/// A `Vector3` a native gave.
pub(crate) fn vector(value: &Value) -> Option<[f32; 3]> {
    let part = |name: &str| value.get(name)?.as_f64().map(|v| v as f32);
    let vector = [part("x")?, part("y")?, part("z")?];
    vector.iter().all(|v| v.is_finite()).then_some(vector)
}

/// An entity as natives take it, from its two cells.
pub(crate) fn entity(guid: u128) -> Value {
    Value::String(format!("{guid:032X}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fault_in_a_native_ends_the_game_naming_the_resource_the_native_and_its_arguments() {
        use romevi_game::lock::Held;
        let fault = romevi_game::guard::Fault {
            code: 0xC000_0005,
            at: 0x1_44AA_D563,
        };
        let native = natives::table()
            .find("_INSERT_OUTFIT_COLLECTION_ITEM")
            .unwrap();
        let item = (0x44E2_1C90u64 << 32) | 0x1234_ABCD;
        let call = described(native, &[json!(3), json!(item as i64)]);
        assert_eq!(
            call,
            format!("_INSERT_OUTFIT_COLLECTION_ITEM(collection = 3, item = {item} ({item:#X}))")
        );
        let ending = fault_ending("wardrobe", Some(native.hash), Some(call), fault, Held::Yes);
        assert_eq!(ending.resource, "wardrobe");
        assert_eq!(ending.native, "_INSERT_OUTFIT_COLLECTION_ITEM");
        assert!(
            ending.reason.starts_with(
                "native _INSERT_OUTFIT_COLLECTION_ITEM(collection = 3, item = 4963"
            ) && ending
                .reason
                .contains("run by wardrobe, failed in the game with an access violation at 0x144aad563; it still held the game's native lock")
                && ending.reason.contains("the game ends instead"),
            "{}",
            ending.reason
        );
        assert!(
            ending.shown.starts_with(
                "The game closed: wardrobe called the game function _INSERT_OUTFIT_COLLECTION_ITEM"
            ) && ending.shown.chars().count() <= 300,
            "{}",
            ending.shown
        );
        // Whatever the lock reads, the game ends; the log says what was read.
        for (held, says) in [
            (Held::No, "had let go"),
            (Held::Unknown, "could not be read"),
        ] {
            let ending = fault_ending("wardrobe", Some(native.hash), None, fault, held);
            assert!(ending.reason.contains(says), "{}", ending.reason);
            assert!(ending.reason.contains("arguments laid out by ROME VI"));
        }
        let ending = fault_ending(FRAMEWORK, None, None, fault, Held::Yes);
        assert_eq!(ending.resource, FRAMEWORK);
        assert!(ending.native.contains("script value"));
        // Whose natives run, outside any call: the framework's; and no call is named.
        assert_eq!(running(), FRAMEWORK);
        assert!(CALLING.with(Cell::get).is_none());
        // Small numbers, negative ones too, are shown as they are.
        let health = natives::table().find("SET_ENTITY_HEALTH").unwrap();
        let call = described(health, &[Value::Null, json!(-1), json!(0x1_0000)]);
        assert!(
            call.starts_with("SET_ENTITY_HEALTH(entity = null, healthAmount = -1, ")
                && call.contains("= 65536 (0x10000)"),
            "{call}"
        );
        // Long arguments are cut.
        let print = natives::table().find("PRINTSTRING").unwrap();
        let long = described(print, &[json!("x".repeat(5000))]);
        assert!(long.chars().count() < 80, "{long}");
    }

    /// What `request` comes to, laid out in `scratch` and handed to a stand-in for the game
    /// that notes the cells it was given.
    fn laid_out(
        scratch: &mut Scratch,
        request: &Request,
    ) -> Result<(&'static natives::Native, Vec<u64>), Failed> {
        let native = find(request).map_err(Failed::Refused)?;
        let mut cells = Vec::new();
        let resource = request.resource.as_deref().unwrap_or(SERVER);
        execute_in(scratch, resource, native, &request.args, |call| {
            cells = call.cells().to_vec();
            Ok(())
        })?;
        Ok((native, cells))
    }

    fn request(name: &str, args: Vec<Value>) -> Request {
        Request {
            id: 1,
            name: name.into(),
            args,
            resource: Some("hud".into()),
        }
    }

    #[test]
    fn what_the_server_asks_is_checked_before_the_game_is_touched() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        // By hash, as the server sends it; by name too.
        let (native, cells) = laid_out(
            &mut scratch,
            &request(
                "0xBA3B9AE430D463F9",
                vec![json!("000000000000000A000000000000000B"), json!(90.0)],
            ),
        )
        .unwrap();
        assert_eq!(native.name, "SET_ENTITY_HEADING");
        assert_eq!(cells, [0xB, 0xA, u64::from(90.0f32.to_bits())]);
        assert!(
            laid_out(
                &mut scratch,
                &request("SET_ENTITY_HEADING", vec![json!(null), json!(1.0)])
            )
            .is_ok()
        );

        for (name, args, why) in [
            ("0x0000000000000001", vec![], "no such native"),
            ("0xBA3B9AE430D463F9", vec![json!(null)], "takes 2 arguments"),
            // An address where an entity belongs.
            (
                "0xBA3B9AE430D463F9",
                vec![json!(0x7FF6_1234_5678u64), json!(1.0)],
                "argument 1",
            ),
            ("VI_CRASH_NOW_INT", vec![json!(1)], "refused"),
            (
                "PRINTSTRING",
                vec![json!(0x7FF6_1234_5678u64)],
                "argument 1",
            ),
        ] {
            match laid_out(&mut scratch, &request(name, args)) {
                Err(Failed::Refused(error)) => assert!(error.contains(why), "{name}: {error}"),
                other => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(scratch.used(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn a_number_pointing_into_memory_in_use_is_refused_naming_the_resource_and_native() {
        let mut scratch = Scratch::heap(SCRATCH_BYTES);
        // Windows maps its shared user data at 0x7FFE0000; the bits above 32 are cut first.
        let shared = 0x7FFE_0010u64;
        for number in [shared, shared | 0x7FF6_0000_0000_0000] {
            let asked = request(
                "SET_ENTITY_HEALTH",
                vec![
                    json!(null),
                    json!(number),
                    json!(null),
                    json!(false),
                    json!(false),
                ],
            );
            match laid_out(&mut scratch, &asked) {
                Err(Failed::Refused(error)) => {
                    assert!(
                        error.starts_with(
                            "SET_ENTITY_HEALTH: argument 2 (`int healthAmount`) from hud"
                        ) && error.contains("0x7ffe0010 points into memory in use"),
                        "{error}"
                    );
                }
                other => panic!("{other:?}"),
            }
        }
        // `Any` too; a string there is ROME VI's own pointer and goes through.
        let any = natives::table()
            .find("_CREATE_BLACKBOARD_FLOAT_LISTENER")
            .unwrap();
        let asked = request(any.name, vec![json!("a key"), json!(shared)]);
        assert!(matches!(
            laid_out(&mut scratch, &asked),
            Err(Failed::Refused(error)) if error.contains("argument 2 (`Any any1`) from hud")
        ));
        let asked = request(any.name, vec![json!("a key"), json!(250)]);
        assert!(laid_out(&mut scratch, &asked).is_ok());
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn running_out_of_native_memory_ends_the_game_and_names_who_asked() {
        // A scratch far too small, as a bug in ROME VI would leave it.
        let mut scratch = Scratch::heap(64);
        let asked = request("PRINTSTRING", vec![json!("hello")]);
        match laid_out(&mut scratch, &asked) {
            Err(Failed::Fatal(ending)) => {
                assert_eq!(
                    (ending.resource.as_str(), ending.native.as_str()),
                    ("hud", "PRINTSTRING")
                );
                assert!(
                    ending.reason.starts_with(
                        "ROME VI ran out of memory for natives while hud ran PRINTSTRING"
                    ),
                    "{}",
                    ending.reason
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(scratch.used(), 0);
    }

    #[test]
    fn calls_on_the_game_s_own_arena_leave_it_as_they_found_it() {
        // The arena the game uses, before its guard page, laid over by the scratch.
        let arena = romevi_game::memory::Arena::new(SCRATCH_BYTES).unwrap();
        // SAFETY: the arena is page-aligned, writable for its size and used by nothing else;
        // the scratch is dropped first.
        let mut scratch = unsafe { Scratch::over(arena.base(), arena.size()) };
        let text = "x".repeat(natives::MAX_TEXT);
        let calls = [
            request("PRINTSTRING", vec![json!(text)]),
            request(
                "GET_MODEL_DIMENSIONS",
                vec![json!(7), json!({"out": "vector3"}), json!({"out": 32})],
            ),
            request(
                "SET_ENTITY_HEALTH",
                vec![
                    json!(null),
                    json!(-1),
                    json!(null),
                    json!(false),
                    json!(false),
                ],
            ),
        ];
        let mut peak = 0;
        for round in 0..100_000 {
            let (_, cells) = laid_out(&mut scratch, &calls[round % calls.len()]).unwrap();
            assert!(!cells.is_empty());
            assert_eq!(scratch.used(), 0);
            if round == calls.len() {
                peak = scratch.peak();
            }
        }
        assert_eq!(scratch.peak(), peak);
        assert!(peak <= arena.size());
        drop(scratch);
    }

    #[test]
    fn every_thread_that_ticks_lays_calls_out_in_the_one_arena_and_none_nests() {
        // The game ticks the framework on whichever worker thread is free: the calls of two
        // frames on two threads share the memory made for the first.
        let memory: Mutex<Option<Memory>> = Mutex::new(None);
        let native = natives::table().find("PRINTSTRING").unwrap();
        let base = |memory: &Mutex<Option<Memory>>| {
            with_memory(memory, native, "hud", |memory| {
                let asked = request("PRINTSTRING", vec![json!("hello")]);
                execute_in(&mut memory.scratch, "hud", native, &asked.args, |_| Ok(()))?;
                Ok(memory._arena.base().as_ptr() as usize)
            })
            .unwrap()
        };
        let first = std::thread::scope(|scope| scope.spawn(|| base(&memory)).join().unwrap());
        let second = std::thread::scope(|scope| scope.spawn(|| base(&memory)).join().unwrap());
        assert_eq!(first, second);
        assert_eq!(base(&memory), first);
        // A call inside a call (on the thread holding the memory) is refused, not waited for.
        let inner = with_memory(&memory, native, "hud", |_| {
            Ok(with_memory(&memory, native, "hud", |_| Ok(())))
        })
        .unwrap();
        match inner {
            Err(Failed::Refused(why)) => {
                assert!(why.contains("cannot run inside another"), "{why}")
            }
            other => panic!("{other:?}"),
        }
        // The same name, whichever thread asks.
        let name = running_name("hud");
        let elsewhere = std::thread::spawn(|| running_name("hud")).join().unwrap();
        assert!(std::ptr::eq(name, elsewhere));
    }

    #[test]
    fn the_server_s_natives_are_written_to_the_log_a_few_hundred_a_minute() {
        let trace = Trace {
            window: Mutex::new((None, 0)),
        };
        let start = Instant::now();
        let native = natives::table().find("GET_ENTITY_MODEL").unwrap();
        let call = described(native, &[json!("000200036B21763C863DA74A99E65474")]);
        let line = trace
            .note(
                start,
                "clothing-probe",
                7,
                &call,
                &Ok(vec![json!(7715711471892928598u64)]),
            )
            .unwrap();
        assert_eq!(
            line,
            "the server ran GET_ENTITY_MODEL(entity = \"000200036B21763C863DA74A99E65474\") for \
             clothing-probe, awaited -> [7715711471892928598]"
        );
        let refused = trace
            .note(
                start,
                "hud",
                0,
                "X(…)",
                &Err("this game build has no such native".into()),
            )
            .unwrap();
        assert!(refused.ends_with("for hud -> refused: this game build has no such native"));
        for _ in 2..Trace::PER_MINUTE {
            assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_some());
        }
        assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_none());
        assert!(trace.note(start, "hud", 0, "X()", &Ok(vec![])).is_none());
        // A minute on: written again, saying how many were left out.
        let later = start + std::time::Duration::from_secs(61);
        let line = trace.note(later, "hud", 0, "X()", &Ok(vec![])).unwrap();
        assert!(
            line.ends_with(
                "(2 more of the server's native calls in the minute before were not written here)"
            ),
            "{line}"
        );
    }

    #[test]
    fn the_framework_s_own_natives_are_where_the_table_says() {
        // The 105 the framework calls by index were recovered from the previous client; the
        // table was built from other people's study of the same build. They agree.
        for (index, native) in romevi_game::natives::CATALOG.iter().enumerate() {
            let listed = natives::table()
                .by_hash(native.id)
                .unwrap_or_else(|| panic!("native {index} is not in the table"));
            assert_eq!(
                listed.offset, native.offset,
                "native {index} ({})",
                listed.name
            );
        }
    }

    #[test]
    fn answers_go_back_only_when_the_server_wants_them() {
        clear();
        answer(0, Ok(vec![json!(1)]));
        answer(0, Err("refused".into()));
        assert!(answers().is_empty());
        answer(7, Ok(vec![json!(true)]));
        answer(8, Err("this game build has no such native".into()));
        let sent = answers();
        assert_eq!(
            sent,
            [
                ToServer::NativeResult {
                    id: 7,
                    error: None,
                    results: vec![json!(true)]
                },
                ToServer::NativeResult {
                    id: 8,
                    error: Some("this game build has no such native".into()),
                    results: vec![]
                },
            ]
        );
        // What could not be sent is kept in order for the next try.
        answer(9, Ok(vec![]));
        unsent(sent);
        let ids: Vec<u64> = answers()
            .into_iter()
            .map(|answer| match answer {
                ToServer::NativeResult { id, .. } => id,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(ids, [7, 8, 9]);
    }
}

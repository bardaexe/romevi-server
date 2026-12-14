//! In-game functions in a player's game: the server's definitions compiled in one Lua state
//! per resource (the game's narrow sandbox, `Sandbox::for_game`), and their runs, as threads,
//! resumed once a frame within a time budget.
//!
//! What a run gives back (`fn.done`, `fn.failed`, `fn.report`) and what it does with the
//! resource's page ([`Page`]) come out of [`Runner::take`].

use super::{
    MAX_FUNCTIONS, describe,
    keys::{self, Keys},
    source, to_lua,
};
use crate::{
    runtime::{Game, Outbound, Resource},
    sandbox::Sandbox,
};
use mlua::{Function, LuaSerdeExt, MultiValue, Thread, ThreadStatus, Value};
use romevi_session::packet::{self, Page, ToServer};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, atomic::AtomicUsize},
    time::{Duration, Instant},
};

/// The most runs one resource has going in a game.
pub const MAX_RUNS: usize = 64;
/// The most resources with in-game functions a game runs.
const MAX_RESOURCES: usize = 64;
/// Messages (`task:send`) a run has not taken yet; the oldest go first.
const MAX_INBOX: usize = 64;
/// Page callbacks one resource takes in the game.
const MAX_CALLBACKS: usize = 64;
/// What one resource says to its page in one frame.
const MAX_PAGES: usize = 256;
/// The largest results a run hands back.
const MAX_RESULTS: usize = packet::MAX_PACKET - 1024;
/// The deepest line an in-game function starts on.
const MAX_LINE: u32 = 200_000;

const BUILT_INS: &str = include_str!("builtins.lua");

/// What the runner has to say since it was last asked.
#[derive(Debug, Default)]
pub struct Turn {
    /// For the server: `fn.done`, `fn.failed`, `fn.report`.
    pub packets: Vec<ToServer>,
    /// For the resources' pages in this game.
    pub pages: Vec<Page>,
    /// `print` in an in-game function: resource, message.
    pub logs: Vec<(String, String)>,
    /// What went wrong outside any run (a definition the game could not compile).
    pub errors: Vec<String>,
}

pub struct Runner {
    spaces: BTreeMap<String, Space>,
    budget: Arc<AtomicUsize>,
    game: Option<Arc<dyn Game>>,
    now: Duration,
    keys: Arc<Mutex<Keys>>,
    /// When the last reports were made, all resources together.
    reports: Arc<Mutex<VecDeque<Duration>>>,
    turn: Turn,
    cursor: usize,
}

/// One resource's in-game functions in this game.
struct Space {
    resource: Resource,
    shared: Arc<Mutex<Shared>>,
    functions: BTreeMap<String, Function>,
    /// Definitions that did not compile here, and why.
    broken: BTreeMap<String, String>,
    built_in: BTreeMap<String, Function>,
    runs: BTreeMap<u64, Run>,
}

struct Run {
    thread: Thread,
    due: Duration,
    /// Its arguments, until it first runs.
    args: Option<Vec<serde_json::Value>>,
    inbox: VecDeque<serde_json::Value>,
}

/// What the in-game API's functions reach, from inside Lua.
#[derive(Default)]
struct Shared {
    /// The run being resumed (or whose message is being handled).
    current: Option<u64>,
    /// `OnMessage` handlers, by run.
    handlers: BTreeMap<u64, Function>,
    packets: Vec<ToServer>,
    pages: Vec<Page>,
    /// `RegisterNUICallback` in the game, by name, with the run that registered it (its
    /// `Report` goes to that run's task while the run is going).
    callbacks: BTreeMap<String, (Function, Option<u64>)>,
}

fn locked<T>(mutex: &Mutex<T>) -> mlua::Result<std::sync::MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// Generic and sided modifier keys stand for each other: the game may report either.
fn same_key(wanted: u32, got: u32) -> bool {
    let generic = |code: u32| match code {
        0xA0 | 0xA1 => 0x10,
        0xA2 | 0xA3 => 0x11,
        0xA4 | 0xA5 => 0x12,
        other => other,
    };
    wanted == got
        || (matches!(wanted, 0x10..=0x12) && generic(got) == wanted)
        || (matches!(got, 0x10..=0x12) && generic(wanted) == got)
}

impl Runner {
    /// `game` runs the natives (none: in-game functions call none).
    pub fn new(game: Option<Arc<dyn Game>>) -> Self {
        Self {
            spaces: BTreeMap::new(),
            budget: Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS)),
            game,
            now: Duration::ZERO,
            keys: Arc::default(),
            reports: Arc::default(),
            turn: Turn::default(),
            cursor: 0,
        }
    }

    /// The resources that have in-game functions here.
    pub fn resources(&self) -> Vec<String> {
        self.spaces.keys().cloned().collect()
    }

    /// What was said since the last call.
    pub fn take(&mut self) -> Turn {
        for (name, space) in &self.spaces {
            if let Ok(mut state) = space.resource.state.lock() {
                for outbound in state.outgoing.drain(..) {
                    if let Outbound::Log { message, .. } = outbound {
                        self.turn.logs.push((name.clone(), message));
                    }
                }
            }
            if let Ok(mut shared) = space.shared.lock() {
                self.turn.packets.append(&mut shared.packets);
                self.turn.pages.append(&mut shared.pages);
            }
        }
        std::mem::take(&mut self.turn)
    }

    /// What an in-game function of `resource` finds here (`crate::surface`).
    pub(crate) fn surface(&mut self, resource: &str) -> mlua::Result<Vec<crate::surface::Global>> {
        let space = self.space(resource).map_err(mlua::Error::runtime)?;
        crate::surface::list(&space.resource.vm.lua)
    }

    /// What the class helper recorded in `resource`'s space here (`crate::surface`).
    pub(crate) fn records(
        &mut self,
        resource: &str,
    ) -> mlua::Result<Vec<crate::surface::ClassRecord>> {
        let space = self.space(resource).map_err(mlua::Error::runtime)?;
        crate::classes::record(&space.resource.vm.lua)
    }

    /// The space of `resource`, made the first time it is needed.
    fn space(&mut self, resource: &str) -> Result<&mut Space, String> {
        if !self.spaces.contains_key(resource) {
            romevi_session::resource::check_name(resource).map_err(|e| e.to_string())?;
            if self.spaces.len() >= MAX_RESOURCES {
                return Err("too many resources run in-game functions in this game".into());
            }
            let space = self
                .make(resource)
                .map_err(|error| format!("{resource}: {}", describe(&error)))?;
            self.spaces.insert(resource.to_owned(), space);
        }
        self.spaces
            .get_mut(resource)
            .ok_or_else(|| "no such resource".to_owned())
    }

    fn make(&self, name: &str) -> mlua::Result<Space> {
        let vm = Sandbox::for_game(Arc::clone(&self.budget))?;
        let resource = Resource::bare(vm);
        let lua = &resource.vm.lua;
        let globals = lua.globals();
        globals.set("Citizen", lua.create_table()?)?;
        crate::output::install(&resource, name)?;
        crate::natives::install_hash(&resource)?;
        lua.load(include_str!("../vectors.lua"))
            .set_name("=vectors")
            .exec()?;
        crate::api::install_json(lua)?;
        if let Some(game) = &self.game {
            crate::natives::install_client(&resource, name, Arc::clone(game))?;
        }
        let owner = name.to_owned();
        globals.set(
            "GetCurrentResourceName",
            lua.create_function(move |_, ()| Ok(owner.clone()))?,
        )?;
        let clock = Arc::clone(&resource.state);
        globals.set(
            "GetGameTimer",
            lua.create_function(move |_, ()| {
                i64::try_from(locked(&clock)?.now.as_millis()).map_err(mlua::Error::external)
            })?,
        )?;
        let wait: Function = lua
            .load("return function(ms) return coroutine.yield(ms or 0) end")
            .set_name("=wait")
            .eval()?;
        globals.set("Wait", wait.clone())?;
        lua.globals()
            .get::<mlua::Table>("Citizen")?
            .set("Wait", wait)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        self.install_runs(lua, &shared, &resource)?;
        self.install_keys(lua)?;
        install_page(lua, &shared, name)?;
        let built_in = lua
            .load(BUILT_INS)
            .set_name("=romevi")
            .eval::<BTreeMap<String, Function>>()?;
        // The scripting API (5.2), beside the old globals until those are deleted.
        let p = crate::classes::install_game(&resource, name)?;
        crate::classes::part(&resource.vm.lua, "ingame/game.rs", || {
            self.install_api(&p, &shared, &resource, name)
        })?;
        crate::classes::load_game(&resource)?;
        Ok(Space {
            resource,
            shared,
            functions: BTreeMap::new(),
            broken: BTreeMap::new(),
            built_in,
            runs: BTreeMap::new(),
        })
    }

    /// `OnMessage(handler)` and `Report(data)`.
    fn install_runs(
        &self,
        lua: &mlua::Lua,
        shared: &Arc<Mutex<Shared>>,
        resource: &Resource,
    ) -> mlua::Result<()> {
        let globals = lua.globals();
        let on = Arc::clone(shared);
        globals.set(
            "OnMessage",
            lua.create_function(move |_, handler: Function| {
                let mut shared = locked(&on)?;
                let task = shared.current.ok_or_else(|| {
                    mlua::Error::runtime("OnMessage works inside an in-game function's run")
                })?;
                shared.handlers.insert(task, handler);
                Ok(())
            })?,
        )?;
        let (out, reports, clock) = (
            Arc::clone(shared),
            Arc::clone(&self.reports),
            Arc::clone(&resource.state),
        );
        globals.set(
            "Report",
            lua.create_function(move |lua, data: Value| {
                let data: serde_json::Value = lua.from_value(data)?;
                let size = serde_json::to_vec(&data).map_or(usize::MAX, |bytes| bytes.len());
                if size > packet::MAX_REPORT {
                    return Err(mlua::Error::runtime(format!(
                        "Report: at most {} KiB of data",
                        packet::MAX_REPORT / 1024
                    )));
                }
                let mut shared = locked(&out)?;
                let task = shared.current.ok_or_else(|| {
                    mlua::Error::runtime(
                        "Report works inside an in-game function's run (or a page callback it \
                         registered, while it runs)",
                    )
                })?;
                let now = locked(&clock)?.now;
                let mut recent = locked(&reports)?;
                while recent
                    .front()
                    .is_some_and(|at| now.saturating_sub(*at) >= Duration::from_secs(1))
                {
                    recent.pop_front();
                }
                // Over the rate the report is dropped; the function is told, and goes on.
                if recent.len() >= packet::MAX_REPORTS_PER_SECOND {
                    return Ok(false);
                }
                recent.push_back(now);
                shared.packets.push(ToServer::Report { task, data });
                Ok(true)
            })?,
        )
    }

    /// The game's primitives of the in-game API (`ingame/api.lua` says what each does).
    fn install_api(
        &self,
        p: &mlua::Table,
        shared: &Arc<Mutex<Shared>>,
        resource: &Resource,
        name: &str,
    ) -> mlua::Result<()> {
        let lua = &resource.vm.lua;
        let globals = lua.globals();
        let (game, owner) = (self.game.clone(), name.to_owned());
        p.set(
            "nativeInvoke",
            lua.create_function(move |lua, (hash, args): (i64, MultiValue)| {
                let fail = |why: String| -> mlua::Result<MultiValue> {
                    Ok(MultiValue::from_iter([
                        Value::Boolean(false),
                        Value::String(lua.create_string(why)?),
                    ]))
                };
                let (native, wire) = match crate::natives::wire(lua, hash, args) {
                    Ok(found) => found,
                    Err(why) => return fail(why),
                };
                let Some(game) = &game else {
                    return fail(format!("{}: natives do not run here", native.name));
                };
                match game.invoke(&owner, native.hash, wire) {
                    Ok(results) => {
                        let mut values = MultiValue::from_iter([Value::Boolean(true)]);
                        for value in &results {
                            values.push_back(crate::api::to_lua(lua, value)?);
                        }
                        Ok(values)
                    }
                    // The game's own reasons name the native already.
                    Err(error) if error.starts_with(&format!("{}:", native.name)) => fail(error),
                    Err(error) => fail(format!("{}: {error}", native.name)),
                }
            })?,
        )?;
        p.set(
            "keyCode",
            lua.create_function(|_, key: Value| {
                Ok(match keys::from_lua(&key) {
                    Ok(code) => (Some(code), None),
                    Err(error) => (None, Some(crate::failure::message(&error))),
                })
            })?,
        )?;
        let state = Arc::clone(&self.keys);
        p.set(
            "keyState",
            lua.create_function(move |_, (which, code): (u8, u32)| {
                let keys = locked(&state)?;
                let list = match which {
                    0 => &keys.held,
                    1 => &keys.pressed,
                    _ => &keys.released,
                };
                Ok(list.iter().any(|got| same_key(code, *got)))
            })?,
        )?;
        p.set("report", globals.get::<Function>("Report")?)?;
        let current = Arc::clone(shared);
        p.set(
            "currentTask",
            lua.create_function(move |_, ()| Ok(locked(&current)?.current))?,
        )?;
        let on = Arc::clone(shared);
        p.set(
            "onMessage",
            lua.create_function(move |_, (task, handler): (u64, Function)| {
                locked(&on)?.handlers.insert(task, handler);
                Ok(())
            })?,
        )?;
        p.set("nuiSend", globals.get::<Function>("SendNUIMessage")?)?;
        p.set("nuiFocus", globals.get::<Function>("SetNuiFocus")?)?;
        p.set(
            "nuiCallback",
            globals.get::<Function>("RegisterNUICallback")?,
        )
    }

    /// `IsKeyDown(key)`, `IsKeyJustPressed(key)`, `IsKeyJustReleased(key)`.
    fn install_keys(&self, lua: &mlua::Lua) -> mlua::Result<()> {
        for (name, which) in [
            ("IsKeyDown", 0),
            ("IsKeyJustPressed", 1),
            ("IsKeyJustReleased", 2),
        ] {
            let state = Arc::clone(&self.keys);
            lua.globals().set(
                name,
                lua.create_function(move |_, key: Value| {
                    let code = keys::from_lua(&key)?;
                    let keys = locked(&state)?;
                    let list = match which {
                        0 => &keys.held,
                        1 => &keys.pressed,
                        _ => &keys.released,
                    };
                    Ok(list.iter().any(|got| same_key(code, *got)))
                })?,
            )?;
        }
        Ok(())
    }

    /// `fn.define`: compile the function, under the globals that hold it on the server.
    pub fn define(&mut self, resource: &str, function: &packet::Function) {
        let place = format!("{}:{}", function.file, function.line);
        let checked = (|| {
            if function.source.len() > packet::MAX_FUNCTION
                || function.file.len() > 256
                || !function.file.starts_with(&format!("{resource}/"))
                || function.line == 0
                || function.line > MAX_LINE
                || function.names.len() > MAX_FUNCTIONS
            {
                return Err("the definition is malformed".to_owned());
            }
            if packet::Function::hash_of(&function.file, function.line, &function.source)
                != function.hash
            {
                return Err("the definition does not match its hash".to_owned());
            }
            Ok(())
        })();
        let space = match self.space(resource) {
            Ok(space) => space,
            Err(error) => {
                self.turn.errors.push(error);
                return;
            }
        };
        let compiled = checked.and_then(|()| {
            if space.functions.len() >= MAX_FUNCTIONS {
                return Err(format!(
                    "a resource defines at most {MAX_FUNCTIONS} in-game functions"
                ));
            }
            space.compile(function).map_err(|error| describe(&error))
        });
        match compiled {
            Ok(compiled) => {
                space.broken.remove(&function.hash);
                space.functions.insert(function.hash.clone(), compiled);
            }
            Err(error) => {
                space.broken.insert(function.hash.clone(), error.clone());
                self.turn
                    .errors
                    .push(format!("{resource}: in-game function at {place}: {error}"));
            }
        }
    }

    /// `fn.forget`: the resource stopped; its functions and runs go, and its page's callbacks
    /// are the server's again.
    pub fn forget(&mut self, resource: &str) {
        if self.spaces.remove(resource).is_some() {
            self.turn.pages.push(Page::Release {
                resource: resource.to_owned(),
            });
        }
    }

    /// `fn.run`: start a run, resumed from the next frame on.
    pub fn run(&mut self, resource: &str, task: u64, function: &str, args: Vec<serde_json::Value>) {
        let now = self.now;
        let started = self.space(resource).and_then(|space| {
            let compiled = space
                .built_in
                .get(function)
                .or_else(|| space.functions.get(function))
                .cloned()
                .ok_or_else(|| match space.broken.get(function) {
                    Some(why) => format!("the game could not load the function: {why}"),
                    None => format!(
                        "{} (its definition was lost); restarting the resource sends it again",
                        super::LOST
                    ),
                })?;
            if space.runs.len() >= MAX_RUNS {
                return Err(format!(
                    "a resource has at most {MAX_RUNS} in-game runs going in one game"
                ));
            }
            if space.runs.contains_key(&task) {
                return Ok(());
            }
            let thread = space
                .resource
                .vm
                .lua
                .create_thread(compiled)
                .map_err(|error| describe(&error))?;
            space.runs.insert(
                task,
                Run {
                    thread,
                    due: now,
                    args: Some(args),
                    inbox: VecDeque::new(),
                },
            );
            Ok(())
        });
        if let Err(error) = started {
            self.turn.packets.push(ToServer::Failed { task, error });
        }
    }

    /// `fn.send`: data for a run's `OnMessage`.
    pub fn send(&mut self, resource: &str, task: u64, data: serde_json::Value) {
        if let Some(run) = self
            .spaces
            .get_mut(resource)
            .and_then(|space| space.runs.get_mut(&task))
        {
            if run.inbox.len() >= MAX_INBOX {
                run.inbox.pop_front();
            }
            run.inbox.push_back(data);
        }
    }

    /// `fn.cancel`: stop a run; nothing is answered.
    pub fn cancel(&mut self, resource: &str, task: u64) {
        if let Some(space) = self.spaces.get_mut(resource)
            && space.runs.remove(&task).is_some()
        {
            space.ended(task);
        }
    }

    /// Whether the resource's code here took the page's callback `name`.
    pub fn takes(&self, resource: &str, name: &str) -> bool {
        self.spaces.get(resource).is_some_and(|space| {
            space
                .shared
                .lock()
                .is_ok_and(|shared| shared.callbacks.contains_key(name))
        })
    }

    /// The resource's page called `name` (a callback the game took): run the handler with the
    /// body and a function that answers.
    pub fn callback(&mut self, resource: &str, name: &str, id: u64, body: &serde_json::Value) {
        let Some(space) = self.spaces.get(resource) else {
            self.turn.pages.push(Page::Reply {
                id,
                status: 404,
                body: serde_json::json!({"error": "no such callback"}),
            });
            return;
        };
        let handler = space
            .shared
            .lock()
            .ok()
            .and_then(|shared| shared.callbacks.get(name).cloned());
        let Some((handler, owner)) = handler else {
            self.turn.pages.push(Page::Reply {
                id,
                status: 404,
                body: serde_json::json!({"error": "no such callback"}),
            });
            return;
        };
        let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lua = &space.resource.vm.lua;
        let result = (|| {
            let (once, shared) = (Arc::clone(&answered), Arc::clone(&space.shared));
            let reply = lua.create_function(move |lua, value: Value| {
                if once.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    return Ok(());
                }
                let body: serde_json::Value = lua.from_value(value)?;
                locked(&shared)?.pages.push(Page::Reply {
                    id,
                    status: 200,
                    body,
                });
                Ok(())
            })?;
            let thread = lua.create_thread(handler)?;
            let args = MultiValue::from_iter([to_lua(lua, body)?, Value::Function(reply)]);
            space.set_current(owner.filter(|task| space.runs.contains_key(task)));
            let result = space.resource.vm.resume(&thread, args);
            space.set_current(None);
            result?;
            if thread.status() == ThreadStatus::Resumable {
                return Err(mlua::Error::runtime("a page callback cannot Wait"));
            }
            Ok(())
        })();
        if let Err(error) = result {
            if !answered.swap(true, std::sync::atomic::Ordering::AcqRel) {
                self.turn.pages.push(Page::Reply {
                    id,
                    status: 500,
                    body: serde_json::json!({"error": "the callback failed"}),
                });
            }
            self.turn.errors.push(format!(
                "{resource}/page callback {name}: {}",
                describe(&error)
            ));
        }
    }

    /// One frame: the keys, then the runs that are due, round the resources, until `budget`
    /// is spent (the rest go on next frame).
    pub fn frame(&mut self, now: Duration, keys: Keys, budget: Duration) {
        let deadline = Instant::now() + budget;
        self.now = now;
        if let Ok(mut held) = self.keys.lock() {
            *held = keys;
        }
        let names: Vec<String> = self.spaces.keys().cloned().collect();
        if names.is_empty() {
            return;
        }
        let mut done = 0;
        for offset in 0..names.len() {
            if Instant::now() >= deadline {
                break;
            }
            let name = &names[(self.cursor + offset) % names.len()];
            if let Some(space) = self.spaces.get_mut(name) {
                if let Ok(mut state) = space.resource.state.lock() {
                    state.now = now;
                }
                space.step(now, deadline, &mut self.turn.packets);
            }
            done += 1;
        }
        self.cursor = (self.cursor + done.max(1)) % names.len();
    }
}

impl Space {
    fn compile(&self, function: &packet::Function) -> mlua::Result<Function> {
        let lua = &self.resource.vm.lua;
        let main = lua
            .load(source::chunk(&function.source, function.line))
            .set_mode(mlua::ChunkMode::Text)
            .set_name(format!("@{}", function.file))
            .into_function()?;
        let thread = lua.create_thread(main)?;
        let made = self.resource.vm.resume(&thread, MultiValue::new())?;
        let Some(Value::Function(compiled)) = made.into_iter().next() else {
            return Err(mlua::Error::runtime("the definition is not a function"));
        };
        for name in &function.names {
            let word = name.bytes().enumerate().all(|(at, byte)| {
                byte == b'_' || byte.is_ascii_alphabetic() || (at > 0 && byte.is_ascii_digit())
            });
            if !word || name.is_empty() || name.len() > 64 {
                return Err(mlua::Error::runtime(format!("`{name}` is not a name")));
            }
            lua.globals().raw_set(name.as_str(), compiled.clone())?;
        }
        Ok(compiled)
    }

    /// Deliver messages, then resume the runs that are due.
    fn step(&mut self, now: Duration, deadline: Instant, packets: &mut Vec<ToServer>) {
        let ids: Vec<u64> = self.runs.keys().copied().collect();
        for task in ids {
            if Instant::now() >= deadline {
                break;
            }
            let outcome = self.turn(task, now);
            if let Some(outcome) = outcome {
                self.runs.remove(&task);
                self.ended(task);
                // What the run reported goes first: the server forgets a run once it ended.
                if let Ok(mut shared) = self.shared.lock() {
                    packets.append(&mut shared.packets);
                }
                packets.push(match outcome {
                    Ok(results) => ToServer::Done { task, results },
                    Err(error) => ToServer::Failed { task, error },
                });
            }
        }
    }

    /// One run's frame. `Some` when it ended.
    fn turn(&mut self, task: u64, now: Duration) -> Option<Result<Vec<serde_json::Value>, String>> {
        let lua = self.resource.vm.lua.clone();
        let run = self.runs.get_mut(&task)?;
        // Messages first, to the handler the run set; before its first frame they wait.
        if run.args.is_none() {
            let handler = self
                .shared
                .lock()
                .ok()
                .and_then(|shared| shared.handlers.get(&task).cloned());
            let messages: Vec<serde_json::Value> = run.inbox.drain(..).collect();
            if let Some(handler) = handler {
                for message in messages {
                    let handled = (|| {
                        let thread = lua.create_thread(handler.clone())?;
                        self.set_current(Some(task));
                        let data = if task & super::MODERN == 0 {
                            to_lua(&lua, &message)?
                        } else {
                            crate::api::to_lua(&lua, &message)?
                        };
                        let result = self
                            .resource
                            .vm
                            .resume(&thread, MultiValue::from_iter([data]));
                        self.set_current(None);
                        result?;
                        if thread.status() == ThreadStatus::Resumable {
                            return Err(mlua::Error::runtime("an OnMessage handler cannot Wait"));
                        }
                        Ok(())
                    })();
                    if let Err(error) = handled {
                        return Some(Err(describe(&error)));
                    }
                }
            }
        }
        let run = self.runs.get_mut(&task)?;
        if run.due > now {
            return None;
        }
        let args = run.args.take();
        let args = match args {
            Some(args) => match args
                .iter()
                .map(|value| self.arriving(task, value))
                .collect::<mlua::Result<MultiValue>>()
            {
                Ok(args) => args,
                Err(error) => return Some(Err(describe(&error))),
            },
            None => MultiValue::new(),
        };
        let thread = self.runs.get(&task).map(|run| run.thread.clone())?;
        self.set_current(Some(task));
        let result = self.resource.vm.resume(&thread, args);
        self.set_current(None);
        match result {
            Ok(values) if thread.status() == ThreadStatus::Resumable => {
                let delay = match values.front() {
                    Some(Value::Integer(ms)) => u64::try_from(*ms).ok(),
                    None | Some(Value::Nil) => Some(0),
                    _ => None,
                };
                match delay {
                    Some(delay) => {
                        if let Some(run) = self.runs.get_mut(&task) {
                            run.due = now.saturating_add(Duration::from_millis(delay));
                        }
                        None
                    }
                    None => Some(Err("Wait takes whole milliseconds, 0 or more".to_owned())),
                }
            }
            Ok(values) => Some(
                self.leaving(task, values)
                    .map_err(|error| format!("its results cannot be sent: {}", describe(&error)))
                    .and_then(|results| {
                        let size = serde_json::to_vec(&results).map_or(usize::MAX, |b| b.len());
                        if size > MAX_RESULTS {
                            Err("its results are too large to send".to_owned())
                        } else {
                            Ok(results)
                        }
                    }),
            ),
            Err(error) => Some(Err(describe(&error))),
        }
    }

    /// Run `task` is over: its message handlers go.
    fn ended(&self, task: u64) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.handlers.remove(&task);
        }
        let lua = &self.resource.vm.lua;
        if let Ok(p) = crate::classes::primitives(lua)
            && let Ok(Some(ended)) = p.get::<Option<Function>>("runEnded")
            && let Ok(thread) = lua.create_thread(ended)
        {
            let _ = self.resource.vm.resume(
                &thread,
                MultiValue::from_iter([Value::Integer(task as i64)]),
            );
        }
    }

    /// A value from the server as the run's code sees it: the scripting API's (`P.inward`:
    /// vectors, handles) for a run of `fn:Run`, the old API's otherwise.
    fn arriving(&self, task: u64, value: &serde_json::Value) -> mlua::Result<Value> {
        let lua = &self.resource.vm.lua;
        if task & super::MODERN == 0 {
            return to_lua(lua, value);
        }
        let plain = crate::api::to_lua(lua, value)?;
        let inward: Function = crate::classes::primitives(lua)?.get("inward")?;
        inward.call(plain)
    }

    /// What a run returned, as JSON: the scripting API's values go through `P.outward`, which
    /// refuses handles.
    fn leaving(&self, task: u64, values: MultiValue) -> mlua::Result<Vec<serde_json::Value>> {
        let lua = &self.resource.vm.lua;
        if task & super::MODERN == 0 {
            return super::to_json(lua, values);
        }
        let outward: Function = crate::classes::primitives(lua)?.get("outward")?;
        values
            .into_iter()
            .map(|value| lua.from_value(outward.call::<Value>(value)?))
            .collect()
    }

    fn set_current(&self, task: Option<u64>) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.current = task;
        }
    }
}

/// The resource's own page, here in the game: `SendNUIMessage`, `SetNuiFocus` and
/// `RegisterNUICallback`.
fn install_page(lua: &mlua::Lua, shared: &Arc<Mutex<Shared>>, name: &str) -> mlua::Result<()> {
    let globals = lua.globals();
    let (out, owner) = (Arc::clone(shared), name.to_owned());
    let page = move |page: Page| -> mlua::Result<()> {
        let mut shared = locked(&out)?;
        if shared.pages.len() >= MAX_PAGES {
            return Err(mlua::Error::runtime(
                "too much said to the page at once: spread it over Wait(0)",
            ));
        }
        shared.pages.push(page);
        Ok(())
    };
    let message = page.clone();
    let resource = owner.clone();
    globals.set(
        "SendNUIMessage",
        lua.create_function(move |lua, data: Value| {
            message(Page::Message {
                resource: resource.clone(),
                data: lua.from_value(data)?,
            })
        })?,
    )?;
    let focus = page.clone();
    let resource = owner.clone();
    globals.set(
        "SetNuiFocus",
        lua.create_function(move |_, (has_focus, has_cursor): (bool, Option<bool>)| {
            focus(Page::Focus {
                resource: resource.clone(),
                focus: has_focus,
                cursor: has_cursor.unwrap_or(false),
            })
        })?,
    )?;
    let (registry, resource) = (Arc::clone(shared), owner);
    globals.set(
        "RegisterNUICallback",
        lua.create_function(move |_, (name, handler): (String, Function)| {
            crate::nui::callback_name(&name)?;
            let mut shared = locked(&registry)?;
            if !shared.callbacks.contains_key(&name) && shared.callbacks.len() >= MAX_CALLBACKS {
                return Err(mlua::Error::runtime(format!(
                    "a resource takes at most {MAX_CALLBACKS} page callbacks in the game"
                )));
            }
            let owner = shared.current;
            if shared
                .callbacks
                .insert(name.clone(), (handler, owner))
                .is_none()
            {
                shared.pages.push(Page::Callback {
                    resource: resource.clone(),
                    name,
                });
            }
            Ok(())
        })?,
    )
}

#[cfg(test)]
mod tests;

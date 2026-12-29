// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The runtime itself: its state, its settings and the hooks and commands resources registered.

use super::*;
use crate::{exports::ExportRegistry, scheduler::Task};
use mlua::Function;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, RwLock, atomic::AtomicUsize},
    time::Duration,
};

/// Variables the server sets (server.toml's `[variables]`, the console) and resources read with
/// `Server.GetSetting`. One store for every resource.
pub type Convars = Arc<RwLock<BTreeMap<String, String>>>;

/// What a resource hooked into: a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookKind {
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub resource: String,
    pub kind: HookKind,
    pub name: String,
}

/// A command a running resource registered.
#[derive(Clone, Debug)]
pub struct CommandInfo {
    pub resource: String,
    pub name: String,
    /// Admins only (players; the console may always run it).
    pub restricted: bool,
    pub spec: Option<crate::CommandSpec>,
}

/// The most hooks or events kept until the server reads them.
pub(super) const RECORD_LIMIT: usize = 256;

/// The most entries the runtime's own queue keeps (what stopped resources left, debug lines).
pub(super) const QUEUE: usize = 256;
/// The most script errors kept until the server reads them.
pub(super) const ERRORS: usize = 64;
/// The most entries waiting in a resource's own outgoing queue.
pub(crate) const RESOURCE_QUEUE: usize = 256;

/// One resource's state, shared between its Lua callbacks and the runtime.
#[derive(Default)]
pub(crate) struct State {
    /// Threads that wait.
    pub tasks: Vec<Task>,
    /// Parked threads woken while a tick had the tasks out (`P.wake`): they wake as the tick
    /// ends. Each once, at most [`crate::scheduler::WOKEN`]; more set `woken_all`.
    pub woken: Vec<mlua::Thread>,
    /// More threads were woken in a tick than `woken` keeps: every parked one wakes as it ends.
    pub woken_all: bool,
    /// What the resource queued for the server.
    pub outgoing: VecDeque<Outbound>,
    /// The players, as last given: the runtime's own list, shared.
    pub players: Arc<[ScriptPlayer]>,
    /// The runtime's clock at the last tick.
    pub now: Duration,
    /// The server's clock that every player's game shares (`Timer.ServerNow`), as the host
    /// gave it; without one, the runtime's own clock.
    pub server_clock: Option<ServerClock>,
    /// Commands: handler, and whether they are restricted.
    pub commands: BTreeMap<String, (Function, bool)>,
    /// Descriptions of the described commands.
    pub specs: BTreeMap<String, crate::CommandSpec>,
    /// Hooks registered since the server last read them.
    pub hooks: Vec<Hook>,
    /// Discord presence set, by player id (-1: everyone).
    pub presence: BTreeMap<i64, crate::Presence>,
    /// Natives awaiting an answer, by call id.
    pub natives: BTreeMap<u64, crate::natives::Waiting>,
    /// `player:GetProfile` calls awaiting the portal.
    pub profiles: BTreeMap<u64, crate::profiles::Asking>,
    /// `player:TakePhoto` calls awaiting the player's game.
    pub photos: BTreeMap<u64, crate::classes::photo::Waiting>,
    /// In-game functions and their runs.
    pub functions: crate::ingame::server::Functions,
    /// HTTP requests.
    pub http: crate::http::Requests,
    /// `Timer.After` and `Timer.Every`.
    pub timers: Vec<crate::classes::TimerEntry>,
    pub next_timer: u64,
    /// `Event.Emit` calls not yet delivered.
    pub emitted: VecDeque<(String, mlua::Table)>,
    /// Handlers by hook id.
    pub listening: BTreeMap<String, i64>,
    /// The rates the resource set on what players' games send it.
    pub rates: super::rate::Rates,
    /// The page callbacks the resource says its page never calls (`AntiCheat.SetTripwire`).
    pub tripwires: std::collections::BTreeSet<String>,
    /// The resource's areas, and who is in each.
    pub areas: crate::classes::area::Areas,
}

impl State {
    pub(crate) fn hooked(&mut self, resource: &str, kind: HookKind, name: &str) {
        if self.hooks.len() < RECORD_LIMIT {
            self.hooks.push(Hook {
                resource: resource.to_owned(),
                kind,
                name: name.to_owned(),
            });
        }
    }
}

/// The server's clock in milliseconds, wrapping at 2^32: what its views carry to every game, so
/// `Timer.ServerNow` gives the same number on the server and in every player's game.
pub type ServerClock = Arc<dyn Fn() -> u32 + Send + Sync>;

/// What the server adds to every resource it starts ([`Runtime::configure`]).
pub(super) type Initializer = Box<dyn Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync>;

/// The running resources of a server, one at a time, on one instruction budget.
pub struct Runtime {
    /// Running resources by name.
    pub(crate) resources: BTreeMap<String, Resource>,
    pub(crate) exports: ExportRegistry,
    /// Script errors for the server to log; the oldest go first.
    pub errors: VecDeque<String>,
    pub(super) convars: Convars,
    pub(super) aces: crate::ace::Aces,
    /// Players whose games take in-game functions.
    pub(crate) joined: BTreeSet<u64>,
    pub(crate) http_limits: crate::http::Limits,
    /// Running resources in the order they started: the order hooks fire in.
    pub(crate) order: Vec<String>,
    /// The time of the last tick.
    pub(crate) now: Duration,
    /// When `Server.OnTick` last fired.
    pub(crate) last_tick: Option<Duration>,
    /// What is left of the current run's instructions, for every resource.
    pub(super) budget: Arc<AtomicUsize>,
    /// `configure`'s initializer, then `also_configure`'s.
    pub(super) initializer: Option<Initializer>,
    pub(super) initializers: Vec<Initializer>,
    /// Where the next tick's round of resources begins.
    pub(super) cursor: usize,
    /// What stopped resources left, and debug lines of the runtime's own.
    pub(super) outgoing: VecDeque<Outbound>,
    /// The player list as last given, for resources that start later.
    pub(super) players: Mutex<Arc<[ScriptPlayer]>>,
    /// The server's clock, as [`Runtime::use_server_clock`] gave it.
    pub(super) server_clock: Option<ServerClock>,
    /// The size of the packet a game sent, until it is known which resource it is for
    /// (`Runtime::arriving`).
    pub(crate) arriving: usize,
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime {
    pub fn new() -> Self {
        Self {
            resources: BTreeMap::new(),
            exports: ExportRegistry::default(),
            errors: VecDeque::new(),
            convars: Convars::default(),
            aces: crate::ace::Aces::default(),
            joined: BTreeSet::new(),
            http_limits: crate::http::Limits::default(),
            order: Vec::new(),
            now: Duration::ZERO,
            last_tick: None,
            budget: Arc::new(AtomicUsize::new(crate::sandbox::INSTRUCTIONS)),
            initializer: None,
            initializers: Vec::new(),
            cursor: 0,
            outgoing: VecDeque::new(),
            players: Mutex::new(Arc::default()),
            server_clock: None,
            arriving: 0,
        }
    }

    /// The server's clock for `Timer.ServerNow`, in milliseconds wrapping at 2^32, read at each
    /// call. Before any start; without one it gives the runtime's own clock, wrapped alike.
    pub fn use_server_clock(&mut self, clock: impl Fn() -> u32 + Send + Sync + 'static) {
        self.server_clock = Some(Arc::new(clock));
    }
    /// Share `convars` with whoever else sets them (the server console). Before any start.
    pub fn use_convars(&mut self, convars: Convars) {
        self.convars = convars;
    }

    pub fn convars(&self) -> Convars {
        Arc::clone(&self.convars)
    }

    /// Share the ACEs with the server and its console. Before any start.
    pub fn use_permissions(&mut self, aces: crate::ace::Aces) {
        self.aces = aces;
    }

    pub fn permissions(&self) -> crate::ace::Aces {
        Arc::clone(&self.aces)
    }

    /// The commands running resources registered, by name.
    pub fn commands(&self) -> Vec<CommandInfo> {
        let mut list = Vec::new();
        for (resource, running) in &self.resources {
            let Ok(state) = running.state.lock() else {
                continue;
            };
            for (name, (_, restricted)) in &state.commands {
                list.push(CommandInfo {
                    resource: resource.clone(),
                    name: name.clone(),
                    restricted: *restricted,
                    spec: state.specs.get(name).cloned(),
                });
            }
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    /// The hooks registered since the last call.
    pub fn hooks(&mut self) -> Vec<Hook> {
        let mut list = Vec::new();
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                list.append(&mut state.hooks);
            }
        }
        list
    }

    /// What runs for each resource started from now on, after the core's primitives and before
    /// the class files: the server adds its own primitives here. Replaces an earlier one given
    /// here (not those of [`Runtime::also_configure`]).
    pub fn configure(
        &mut self,
        initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static,
    ) {
        self.initializer = Some(Box::new(initialize));
    }

    /// One more initializer, run after [`Runtime::configure`]'s and those added before it.
    pub fn also_configure(
        &mut self,
        initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static,
    ) {
        self.initializers.push(Box::new(initialize));
    }
}

impl Drop for Runtime {
    /// Every resource stops as [`Runtime::stop`] stops it, so each hears `Resource.OnStopping`.
    fn drop(&mut self) {
        for name in self.names() {
            if let Err(error) = self.stop(&name) {
                eprintln!("resource {name} teardown failed: {error}");
            }
        }
    }
}

pub(super) fn lock(state: &Arc<Mutex<State>>) -> mlua::Result<MutexGuard<'_, State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

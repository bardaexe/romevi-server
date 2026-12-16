// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{exports::ExportRegistry, manifest::Manifest, sandbox::Sandbox, scheduler::Task};
use mlua::{Function, Table, Value};
use romevi_session::resource::cache::CachedResource;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, MutexGuard, RwLock, atomic::AtomicUsize},
    time::{Duration, Instant},
};
/// Variables the server sets (server.cfg `set`, the console) and resources read with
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
const RECORD_LIMIT: usize = 256;

/// The most entries the runtime's own queue keeps (what stopped resources left, debug lines).
const QUEUE: usize = 256;
/// The most script errors kept until the server reads them.
const ERRORS: usize = 64;

/// A player as the server lists them for scripts.
#[derive(Clone, Debug)]
pub struct ScriptPlayer {
    /// Their id in the session.
    pub id: u64,
    /// Their in-game name.
    pub name: String,
    /// `romevi:<profile id>`, when known.
    pub identifier: Option<String>,
    /// Where the server last accepted them; none until they have a pose.
    pub coords: Option<[f32; 3]>,
    /// Whether their accepted motion is dead; none until they have a pose.
    pub dead: Option<bool>,
    /// A member of `group.admin`.
    pub admin: bool,
    /// The portal account they signed in with.
    pub account: Option<String>,
    /// Health as the server keeps it, in game units; none until their game reported it.
    pub health: Option<f32>,
}

impl ScriptPlayer {
    /// What `player:GetIdentifiers()` returns: `account:<portal id>`, then `romevi:<profile>`.
    /// The account comes first: the one to save data under.
    pub fn identifiers(&self) -> Vec<String> {
        self.account
            .iter()
            .map(|account| format!("account:{account}"))
            .chain(self.identifier.iter().cloned())
            .collect()
    }
}

/// What a resource sets for fights between players; the server's referee applies it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum FightRule {
    /// A weapon's damage in points of a 100-point bar; none: the server's table again.
    WeaponDamage { weapon: u32, damage: Option<f32> },
    /// Whether players on the same team hurt each other (on by default).
    FriendlyFire { enabled: bool },
    /// The player's team; none: no team.
    Team { player: u64, team: Option<String> },
    /// A safe zone: a circle on the ground, any height; no radius removes it.
    SafeZone {
        name: String,
        center: [f32; 3],
        radius: Option<f32>,
    },
}

/// What the runtime hands the server ([`Runtime::drain`]).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Outbound {
    /// A line for the server's console: a script's `print`, a warning at start.
    Log { resource: String, message: String },
    /// A debug line: something that went wrong for a resource without being its script's error.
    Debug { resource: String, message: String },
    /// Remove the player from the server.
    Drop { player: u64, reason: String },
    /// Move the player.
    Teleport { player: u64, coords: [f32; 3] },
    /// Put the player in the world; the server shows them once their game confirms.
    Spawn {
        player: u64,
        position: [f32; 3],
        heading: f32,
    },
    /// Take the player out of the world until spawned again.
    Despawn { player: u64 },
    /// A rule for fights between players; the resource's rules go when it stops.
    Fight { resource: String, rule: FightRule },
    /// `Command.Run`: run as `resource.<name>` if its ACEs allow; with a player, as that player.
    Command {
        resource: String,
        line: String,
        player: Option<u64>,
    },
    /// A command handler's answer; player 0 is the console.
    Reply {
        resource: String,
        player: u64,
        text: String,
    },
    /// `Nui.Send` to the resource's page in a player's game (-1: everyone).
    NuiMessage {
        target: i64,
        resource: String,
        data: serde_json::Value,
    },
    /// `Nui.SetFocus`.
    NuiFocus {
        target: i64,
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// Run a native in a player's game (-1: everyone); `id` 0 wants no answer.
    Native {
        target: i64,
        id: u64,
        hash: u64,
        args: Vec<serde_json::Value>,
        resource: String,
    },
    /// A rule or order for explosions, projectiles and fire.
    Blast {
        resource: String,
        blast: crate::blasts::Blast,
    },
    /// What a `Nui.OnCallback` handler answered the page with.
    NuiReply {
        player: u64,
        id: u64,
        status: u16,
        body: serde_json::Value,
    },
    /// Give a player's game an in-game function of the resource.
    Define {
        target: u64,
        resource: String,
        function: romevi_session::packet::Function,
    },
    /// The resource stopped: every game forgets its in-game functions and runs.
    Forget { resource: String },
    /// Run an in-game function (its hash, or a built-in name) in a player's game.
    Run {
        player: u64,
        resource: String,
        task: u64,
        function: String,
        args: Vec<serde_json::Value>,
    },
    /// `task:Send(data)`.
    Send {
        player: u64,
        resource: String,
        task: u64,
        data: serde_json::Value,
    },
    /// `task:Cancel()`.
    Cancel {
        player: u64,
        resource: String,
        task: u64,
    },
    /// `player:GetProfile`: ask the portal; [`Runtime::profile_result`] takes the answer.
    Profile {
        player: u64,
        id: u64,
        fields: Vec<String>,
        resource: String,
    },
}

/// The game an in-game function runs in.
pub trait Game: Send + Sync {
    /// Run the native registered as `hash`, with arguments in the wire form of
    /// `romevi_session::natives`, for a script of `resource`: its results, or why not.
    fn invoke(
        &self,
        resource: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String>;
}

/// One resource's state, shared between its Lua callbacks and the runtime.
#[derive(Default)]
pub(crate) struct State {
    /// Threads that wait.
    pub tasks: Vec<Task>,
    /// What the resource queued for the server.
    pub outgoing: VecDeque<Outbound>,
    /// The players, as last given.
    pub players: Vec<ScriptPlayer>,
    /// The runtime's clock at the last tick.
    pub now: Duration,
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

/// A resource: its Lua state and the state its callbacks share with the runtime.
pub(crate) struct Resource {
    pub vm: Sandbox,
    pub state: Arc<Mutex<State>>,
}

impl Resource {
    /// A resource with nothing installed yet.
    pub(crate) fn bare(vm: Sandbox) -> Self {
        Self {
            vm,
            state: Arc::default(),
        }
    }
}

/// What the server adds to every resource it starts ([`Runtime::configure`]).
type Initializer = Box<dyn Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync>;

/// The running resources of a server, one at a time, on one instruction budget.
pub struct Runtime {
    /// Running resources by name.
    pub(crate) resources: BTreeMap<String, Resource>,
    pub(crate) exports: ExportRegistry,
    /// Script errors for the server to log; the oldest go first.
    pub errors: VecDeque<String>,
    convars: Convars,
    aces: crate::ace::Aces,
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
    budget: Arc<AtomicUsize>,
    /// `configure`'s initializer, then `also_configure`'s.
    initializer: Option<Initializer>,
    initializers: Vec<Initializer>,
    /// Where the next tick's round of resources begins.
    cursor: usize,
    /// What stopped resources left, and debug lines of the runtime's own.
    outgoing: VecDeque<Outbound>,
    /// The player list as last given, for resources that start later.
    players: Mutex<Vec<ScriptPlayer>>,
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
            players: Mutex::new(Vec::new()),
        }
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

    /// Start the resource whose files `bundle` holds: its manifest, the API, then its scripts in
    /// the manifest's order. A start that fails leaves nothing of the resource behind.
    pub fn start(&mut self, bundle: &CachedResource) -> mlua::Result<()> {
        let name = bundle.info.name.as_str();
        romevi_session::resource::check_name(name).map_err(mlua::Error::external)?;
        if self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource already started"));
        }
        let Some(source) = bundle.files.get(crate::manifest::FILE) else {
            return Err(mlua::Error::runtime("the resource has no manifest.lua"));
        };
        let manifest = Manifest::parse(source).map_err(mlua::Error::external)?;
        let resource = Resource::bare(Sandbox::with_budget(Arc::clone(&self.budget))?);
        if let Err(error) = self.prepare(&resource, bundle, &manifest) {
            if let Err(cleanup) = self.exports.remove(name) {
                self.record(format!("{name} startup cleanup: {cleanup}"));
            }
            // Dropped here: its Lua state goes with it.
            drop(resource);
            return Err(error);
        }
        self.resources.insert(name.to_owned(), resource);
        self.order.push(name.to_owned());
        self.started(name);
        Ok(())
    }

    /// Everything a resource gets before it runs, then its scripts, in the order the other
    /// modules rely on.
    fn prepare(
        &self,
        resource: &Resource,
        bundle: &CachedResource,
        manifest: &Manifest,
    ) -> mlua::Result<()> {
        let name = bundle.info.name.as_str();
        let lua = &resource.vm.lua;
        {
            let players = self
                .players
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .clone();
            let mut state = lock(&resource.state)?;
            state.players = players;
            state.now = self.now;
        }
        crate::output::install(resource, name)?;
        crate::exports::register(resource, name, &self.exports)?;
        crate::http::setup(resource, self.http_limits)?;
        crate::classes::install(
            resource,
            crate::classes::Context {
                name,
                bundle,
                convars: Arc::clone(&self.convars),
                aces: Arc::clone(&self.aces),
                exports: self.exports.clone(),
                budget: Arc::clone(&self.budget),
            },
        )?;
        if let Some(initialize) = &self.initializer {
            crate::classes::part(lua, "Runtime::configure's initializer", || {
                initialize(name, lua)
            })?;
        }
        for (index, initialize) in self.initializers.iter().enumerate() {
            let owner = format!("Runtime::also_configure's initializer {}", index + 1);
            crate::classes::part(lua, &owner, || initialize(name, lua))?;
        }
        crate::classes::load(resource)?;
        let ran = install_require(resource, name, bundle, manifest)?;
        let scripts = manifest
            .scripts
            .iter()
            .filter_map(|path| {
                let text = std::str::from_utf8(bundle.files.get(path)?).ok()?;
                Some((path.clone(), text.to_owned()))
            })
            .collect();
        crate::ingame::server::open(resource, scripts)?;
        lock(&resource.state)?.functions.joined = self.joined.clone();
        for path in &manifest.scripts {
            let Some(bytes) = bundle.files.get(path) else {
                return Err(mlua::Error::runtime(format!("missing script {path}")));
            };
            // An earlier script required it: it ran then.
            if ran.contains_key(path.as_str())? {
                continue;
            }
            ran.raw_set(path.as_str(), true)?;
            let chunk = format!("@{name}/{path}");
            crate::classes::exec(resource, bytes, (chunk.as_str(), path.as_str()), &ran)?;
        }
        let warnings = crate::ingame::server::finish(resource, name)?;
        let mut state = lock(&resource.state)?;
        for warning in warnings {
            state.outgoing.push_back(Outbound::Log {
                resource: name.to_owned(),
                message: format!("warning: {warning}"),
            });
        }
        Ok(())
    }

    /// Stop resource `name`: it hears `Resource.OnStopping` first, and once this returns nothing
    /// keeps its Lua state alive.
    pub fn stop(&mut self, name: &str) -> mlua::Result<()> {
        if !self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource is not running"));
        }
        self.stopping(name);
        self.stop_functions(name);
        self.order.retain(|running| running != name);
        let resource = self.resources.remove(name);
        let moved = match resource.as_ref().map(|resource| resource.state.lock()) {
            Some(Ok(mut state)) => {
                let left = std::mem::take(&mut state.outgoing);
                drop(state);
                self.outgoing.extend(left);
                if self.outgoing.len() > QUEUE {
                    self.outgoing.truncate(QUEUE);
                    self.record("resource stop event limit".to_owned());
                }
                Ok(())
            }
            Some(Err(error)) => Err(mlua::Error::runtime(error.to_string())),
            None => Ok(()),
        };
        let removed = self.exports.remove(name);
        drop(resource);
        moved.and(removed)
    }

    /// The running resources' names, in name order.
    pub fn names(&self) -> Vec<String> {
        self.resources.keys().cloned().collect()
    }

    /// The players who are here, for every running resource and those that start later. A
    /// player who left takes the presence resources set for them along.
    pub fn set_players(&self, players: &[ScriptPlayer]) {
        if let Ok(mut kept) = self.players.lock() {
            *kept = players.to_vec();
        }
        for resource in self.resources.values() {
            let Ok(mut state) = resource.state.lock() else {
                continue;
            };
            state.players = players.to_vec();
            state.presence.retain(|target, _| {
                *target == crate::presence::EVERYONE
                    || players
                        .iter()
                        .any(|player| i64::try_from(player.id).is_ok_and(|id| id == *target))
            });
        }
    }

    /// The Discord presence the running resources set for `player`: everyone's first, then the
    /// player's own, each across resources in name order. None when they set nothing.
    pub fn presence(&self, player: u64) -> Option<crate::Presence> {
        let player = i64::try_from(player).ok()?;
        let mut merged = crate::Presence::default();
        for target in [crate::presence::EVERYONE, player] {
            for resource in self.resources.values() {
                if let Ok(state) = resource.state.lock()
                    && let Some(layer) = state.presence.get(&target)
                {
                    merged.overlay(layer);
                }
            }
        }
        (!merged.is_empty()).then_some(merged)
    }

    /// A player's page called `Nui.call(name, body)`: the resource's `Nui.OnCallback` handler
    /// answers. A page that calls what nobody registered is answered 404, and one whose
    /// handler fails, 500 (nui.rs).
    pub fn nui_callback(
        &mut self,
        resource: &str,
        name: &str,
        (player, id): (u64, u64),
        body: &serde_json::Value,
    ) {
        if self.nui_hook(resource, name, (player, id), body) {
            return;
        }
        if let Some(running) = self.resources.get(resource)
            && let Ok(mut state) = running.state.lock()
            && state.outgoing.len() < 256
        {
            state.outgoing.push_back(Outbound::NuiReply {
                player,
                id,
                status: 404,
                body: serde_json::json!({"error": "no such callback"}),
            });
        }
    }

    /// One server frame: HTTP answers, the clock, events and `Server.OnTick`, then the running
    /// resources' timers and waiting threads while the wall clock stays within `budget`. A tick
    /// that runs out of time goes on next time with the first resource it left out.
    pub fn tick(&mut self, now: Duration, budget: Duration) {
        let start = Instant::now();
        let deadline = start
            .checked_add(budget)
            .unwrap_or_else(|| start + Duration::from_secs(3600));
        self.deliver_http();
        self.before_tick(now);
        let names = self.names();
        let mut errors = Vec::new();
        if !names.is_empty() {
            let first = self.cursor % names.len();
            let mut visited = 0;
            for offset in 0..names.len() {
                if start.elapsed() >= budget {
                    break;
                }
                visited += 1;
                let name = &names[(first + offset) % names.len()];
                let Some(resource) = self.resources.get(name) else {
                    continue;
                };
                errors.extend(crate::classes::tick_timers(resource, name));
                errors.extend(
                    crate::scheduler::tick(resource, (now, deadline))
                        .iter()
                        .map(|error| crate::failure::in_handler(name, "thread", error)),
                );
                errors.extend(crate::classes::unhandled_rejections(resource, name));
            }
            self.cursor = (first + visited) % names.len();
        }
        for error in errors {
            self.record(error);
        }
        self.expire_natives(now);
        self.expire_profiles(now);
    }

    /// Everything queued for the server: the runtime's own queue first, then each running
    /// resource's, in name order.
    pub fn drain(&mut self) -> Vec<Outbound> {
        let mut out: Vec<Outbound> = self.outgoing.drain(..).collect();
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                out.extend(state.outgoing.drain(..));
            }
        }
        out
    }

    /// One error line for the server. A waiting thread that ended quietly (its player left, or
    /// its resource is stopping) is no error: a debug line says so.
    pub(crate) fn record(&mut self, error: String) {
        if let Some((_, after)) = error.split_once(crate::failure::QUIET) {
            let resource = error.split('/').next().unwrap_or_default().to_owned();
            let message = after.lines().next().unwrap_or_default();
            if self.outgoing.len() < QUEUE {
                self.outgoing.push_back(Outbound::Debug {
                    resource,
                    message: format!("a waiting thread ended: {message}"),
                });
            }
            return;
        }
        if self.errors.len() >= ERRORS {
            self.errors.pop_front();
        }
        self.errors.push_back(error);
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

fn lock(state: &Arc<Mutex<State>>) -> mlua::Result<MutexGuard<'_, State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// The resource's `require`, and the table of the scripts that ran: by path, what each returned
/// (`true` for nothing, or while it is still running). Only the manifest's scripts can be
/// required, each once; a required script runs within the call.
fn install_require(
    resource: &Resource,
    name: &str,
    bundle: &CachedResource,
    manifest: &Manifest,
) -> mlua::Result<Table> {
    let lua = &resource.vm.lua;
    let ran = lua.create_table()?;
    let scripts: BTreeMap<String, Vec<u8>> = manifest
        .scripts
        .iter()
        .filter_map(|path| Some((path.clone(), bundle.files.get(path)?.clone())))
        .collect();
    let (table, owner) = (ran.clone(), name.to_owned());
    let require = lua.create_function(move |lua, wanted: mlua::String| {
        let wanted = wanted.to_str()?.to_owned();
        let path = if wanted.ends_with(".lua") {
            wanted
        } else {
            format!("{}.lua", wanted.replace('.', "/"))
        };
        let done: Value = table.raw_get(path.as_str())?;
        if !done.is_nil() {
            return Ok(done);
        }
        let Some(bytes) = scripts.get(&path) else {
            return Err(mlua::Error::runtime(
                "require is limited to declared resource scripts",
            ));
        };
        table.raw_set(path.as_str(), true)?;
        let returned = lua
            .load(bytes.as_slice())
            .set_mode(mlua::ChunkMode::Text)
            .set_name(format!("@{owner}/{path}"))
            .call::<Value>(());
        match returned {
            Ok(Value::Nil) => Ok(Value::Boolean(true)),
            Ok(value) => {
                table.raw_set(path.as_str(), value.clone())?;
                Ok(value)
            }
            Err(error) => {
                table.raw_set(path.as_str(), Value::Nil)?;
                Err(error)
            }
        }
    })?;
    lua.globals().set("require", require)?;
    Ok(ran)
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use romevi_session::resource::{ResourceInfo, cache::version_hash};

    fn bundle(name: &str, script: &str) -> CachedResource {
        let files = BTreeMap::from([
            ("manifest.lua".to_owned(), b"script 'main.lua'".to_vec()),
            ("main.lua".to_owned(), script.as_bytes().to_vec()),
        ]);
        CachedResource {
            info: ResourceInfo {
                name: name.into(),
                version_hash: version_hash(&files),
            },
            files,
        }
    }

    fn player(id: u64) -> ScriptPlayer {
        ScriptPlayer {
            id,
            name: "Ana".into(),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        }
    }
    #[test]
    fn identifiers_put_the_portal_account_first() {
        let mut runtime = Runtime::new();
        let player = |id, profile: Option<&str>, account: Option<&str>| ScriptPlayer {
            id,
            name: "Ana".into(),
            identifier: profile.map(|p| format!("romevi:{p}")),
            coords: None,
            dead: None,
            admin: false,
            account: account.map(str::to_owned),
            health: None,
        };
        let both = player(3, Some("77"), Some("3f2a"));
        assert_eq!(both.identifiers(), ["account:3f2a", "romevi:77"]);
        assert_eq!(
            crate::ace::player_principals(&both),
            [
                "player.3",
                "identifier.account:3f2a",
                "identifier.romevi:77"
            ]
        );
        runtime
            .start(&bundle(
                "probe",
                r#"
            Event.On('check', function()
            local all = Player.Get(3):GetIdentifiers()
            assert(#all == 2 and all[1] == 'account:3f2a' and all[2] == 'romevi:77')
            assert(Player.Get(9) == nil, 'no such player')
            local four = Player.Get(4):GetIdentifiers()
            assert(#four == 1 and four[1] == 'romevi:78')
            assert(#Player.Get(5):GetIdentifiers() == 0)
            print('checked')
            end)
        "#,
            ))
            .unwrap();
        runtime.set_players(&[both, player(4, Some("78"), None), player(5, None, None)]);
        assert!(runtime.fire("event check", &[]));
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        assert!(
            matches!(&runtime.drain()[..], [Outbound::Log { message, .. }] if message == "checked")
        );
    }

    #[test]
    fn a_json_null_is_nil_in_the_api_s_events_page_callbacks_and_exports() {
        let mut runtime = Runtime::new();
        runtime
            .start(
                &bundle(
                    "provider",
                    r#"
            Resource.Export('Nothing', function(given, inside) return NULL, { inner = NULL, seen = given == nil and inside.inner == nil } end)
        "#,
                ))
            .unwrap();
        // mlua's `null` placeholder, as a value could still carry it into a script.
        runtime.resources["provider"]
            .vm
            .lua
            .globals()
            .set("NULL", Value::NULL)
            .unwrap();
        runtime
            .start(&bundle(
                "feed",
                r#"
            Event.On('feed:relayed', function(first, rest)
                relayed = first == nil and rest.inner == nil and rest.kept == 1
            end)
            Nui.OnCallback('picked', function(player, body)
                picked = body.choice == nil
                return {}
            end)
            Command.Register('relay', function()
                Event.Emit('feed:relayed', nil, { inner = nil, kept = 1 })
                local value, table = Resource.Import('provider').Nothing(NULL, { inner = NULL })
                exported = value == nil and table.inner == nil and table.seen
            end)
        "#,
            ))
            .unwrap();
        runtime.resources["feed"]
            .vm
            .lua
            .globals()
            .set("NULL", Value::NULL)
            .unwrap();
        runtime.set_players(&[player(1)]);
        runtime.nui_callback(
            "feed",
            "picked",
            (1, 7),
            &serde_json::json!({"choice": null}),
        );
        runtime.command(0, "relay", true).unwrap();
        // An emitted event is heard at the next tick.
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        let lua = &runtime.resources["feed"].vm.lua;
        let read = |code: &str| lua.load(code).eval::<Value>().unwrap();
        for global in [
            "return relayed",
            "return picked",
            "return exported",
            "return Player.Get(99) == nil",
        ] {
            assert_eq!(read(global), Value::Boolean(true), "{global}");
        }
    }

    #[test]
    fn the_api_s_described_commands_options_and_settings() {
        let mut runtime = Runtime::new();
        runtime
            .convars()
            .write()
            .unwrap()
            .insert("greeting".into(), "hi".into());
        runtime
            .start(
                &bundle(
                    "core",
                    r#"
            local got
            Resource.Export('Got', function() return got end)
            Command.Register('heal', function(player, args, raw, options)
                got = { args[1].Id, args[2], options.silent, options.reason, Server.GetSetting('greeting', 'x'),
                        Server.GetSetting('missing', 'fallback'), Server.GetSetting('missing', 7), player == nil }
            end, {
                restricted = true,
                help = 'Heal a player',
                params = { { name = 'player', type = 'player' }, { name = 'amount', type = 'number', optional = true } },
                options = { { name = 'silent' }, { name = 'reason', value = 'text' } },
            })
            Command.Register('plain', function() end)
        "#,
                ))
            .unwrap();
        let hooks = runtime.hooks();
        assert_eq!(
            hooks
                .iter()
                .map(|h| (h.kind, h.name.as_str()))
                .collect::<Vec<_>>(),
            [(HookKind::Command, "heal"), (HookKind::Command, "plain")]
        );
        assert!(runtime.hooks().is_empty(), "read once");
        let commands = runtime.commands();
        assert_eq!(commands.len(), 2);
        assert_eq!(
            commands[0].spec.as_ref().unwrap().usage("heal"),
            "heal <player> [amount] [--silent] [--reason <text>]"
        );
        assert!(commands[0].restricted && commands[1].spec.is_none());
        assert!(!commands[1].restricted);
        runtime.set_players(&[player(3)]);
        let refused = runtime.command(0, "heal 9", true).unwrap_err();
        assert!(
            crate::refusal(&refused).is_some_and(|t| t.contains("usage: heal <player>")),
            "{refused}"
        );
        runtime
            .command(0, "/heal 3 --silent 40 --reason fell", true)
            .unwrap();
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        runtime
            .start(
                &bundle(
                    "probe",
                    r#"
            local got = Resource.Import('core').Got()
            -- The player as a Player; a number as a number.
            assert(got[1] == 3 and got[2] == 40 and math.type(got[2]) == 'integer', 'args without options')
            assert(got[3] == true and got[4] == 'fell', 'options')
            assert(got[5] == 'hi' and got[6] == 'fallback' and got[7] == 7, 'settings')
            assert(got[8], 'the console is no player')
        "#,
                ))
            .unwrap();
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    fn logs(runtime: &mut Runtime) -> Vec<String> {
        runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Log { message, .. } => Some(message),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn dropping_the_runtime_frees_states_that_hold_each_others_functions() {
        let mut runtime = Runtime::new();
        runtime
            .start(&bundle(
                "provider",
                r#"
            local kept
            Resource.Export('Tools', function()
                return {
                    add = function(a, b) return a + b end,
                    keep = function(fn) kept = fn end,
                    call = function() return kept() end,
                }
            end)
        "#,
            ))
            .unwrap();
        runtime
            .start(&bundle(
                "consumer",
                r#"
            local tools = Resource.Import('provider').Tools()
            tools.keep(function() return tools.add(2, 3) end)
            assert(tools.call() == 5, 'the callback reaches the adder')
            Resource.Export('Fire', function() return tools.call() end)
        "#,
            ))
            .unwrap();
        runtime
            .start(&bundle(
                "probe",
                "assert(Resource.Import('consumer').Fire() == 5)",
            ))
            .unwrap();
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        let states: Vec<mlua::WeakLua> = ["provider", "consumer", "probe"]
            .iter()
            .map(|name| runtime.resources[*name].vm.lua.weak())
            .collect();
        drop(runtime);
        assert!(states.iter().all(|state| state.try_upgrade().is_none()));
    }

    #[test]
    fn a_stopped_provider_is_freed_and_what_others_kept_of_it_refuses() {
        let mut runtime = Runtime::new();
        runtime
            .start(&bundle(
                "provider",
                "Resource.Export('Make', function() return { ping = function() return 'pong' end } end)",
            ))
            .unwrap();
        runtime
            .start(&bundle(
                "consumer",
                r#"
            local made = Resource.Import('provider').Make()
            assert(made.ping() == 'pong')
            Resource.Export('Check', function()
                local ok, why = pcall(made.ping)
                return not ok and tostring(why):find('export resource stopped', 1, true) ~= nil
            end)
        "#,
            ))
            .unwrap();
        let provider = runtime.resources["provider"].vm.lua.weak();
        runtime.stop("provider").unwrap();
        assert!(
            provider.try_upgrade().is_none(),
            "the provider's state is freed"
        );
        assert_eq!(runtime.names(), ["consumer"]);
        runtime
            .start(&bundle(
                "third",
                "assert(Resource.Import('consumer').Check(), 'refused') print('checked')",
            ))
            .unwrap();
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        assert_eq!(logs(&mut runtime), ["checked"]);
    }

    #[test]
    fn a_failed_initializer_leaves_nothing_behind() {
        let seen: Arc<Mutex<Vec<mlua::WeakLua>>> = Arc::default();
        let mut runtime = Runtime::new();
        let noted = Arc::clone(&seen);
        runtime.configure(move |_, lua| {
            noted.lock().unwrap().push(lua.weak());
            Err(mlua::Error::runtime("the initializer failed"))
        });
        let script = "Resource.Export('Hello', function() return 'hello' end)";
        let error = runtime.start(&bundle("greeter", script)).unwrap_err();
        assert!(
            error.to_string().contains("the initializer failed"),
            "{error}"
        );
        assert!(runtime.names().is_empty());
        {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert!(seen.iter().all(|state| state.try_upgrade().is_none()));
        }
        runtime.configure(|_, _| Ok(()));
        runtime.start(&bundle("greeter", script)).unwrap();
        runtime
            .start(&bundle(
                "listener",
                "print(Resource.Import('greeter').Hello())",
            ))
            .unwrap();
        assert_eq!(logs(&mut runtime), ["hello"]);
    }

    #[test]
    fn stopping_releases_handlers_threads_and_commands_after_on_stopping() {
        use std::sync::atomic::Ordering;
        let count = Arc::new(AtomicUsize::new(0));
        let mut runtime = Runtime::new();
        let counter = Arc::clone(&count);
        runtime.configure(move |_, lua| {
            let counter = Arc::clone(&counter);
            let counted = lua.create_function(move |_, ()| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })?;
            lua.globals().set("counted", counted)
        });
        let script = r#"
            Resource.OnStopping(function(name) if name == 'worker' then counted() end end)
            Event.On('worker:ping', function() print('pinged') end)
            Thread.Create(function() while true do Thread.Wait(10) end end)
            Command.Register('work', function() print('worked') end)
        "#;
        runtime.start(&bundle("worker", script)).unwrap();
        runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
        runtime.command(0, "work", true).unwrap();
        let worker = runtime.resources["worker"].vm.lua.weak();
        runtime.stop("worker").unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(worker.try_upgrade().is_none(), "the state is freed");
        assert!(
            runtime.command(0, "work", true).is_err(),
            "its command went"
        );
        runtime
            .start(&bundle(
                "worker",
                "Resource.OnStopping(function(name) if name == 'worker' then counted() end end)",
            ))
            .unwrap();
        drop(runtime);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_thread_that_ended_quietly_is_a_debug_line_and_errors_keep_the_last_64() {
        let mut runtime = Runtime::new();
        runtime.record("res/x: (ended quietly) gone\nstack traceback:".to_owned());
        assert!(runtime.errors.is_empty());
        let out = runtime.drain();
        assert!(
            matches!(&out[..], [Outbound::Debug { resource, message }]
                if resource == "res" && message == "a waiting thread ended: gone"),
            "{out:?}"
        );
        for index in 0..65 {
            runtime.record(format!("error {index}"));
        }
        assert_eq!(runtime.errors.len(), 64);
        assert_eq!(runtime.errors.front().map(String::as_str), Some("error 1"));
        assert_eq!(runtime.errors.back().map(String::as_str), Some("error 64"));
    }
}

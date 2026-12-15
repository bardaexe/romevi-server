// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{exports::ExportRegistry, manifest::Manifest, sandbox::Sandbox, scheduler::Task};
use mlua::{Function, Table, Value};
use romevi_session::resource::cache::CachedResource;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, RwLock},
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

#[derive(Clone, Debug)]
pub struct ScriptPlayer {
    pub id: u64,
    pub name: String,
    pub identifier: Option<String>,
    pub coords: Option<[f32; 3]>,
    /// Accepted server motion's death state; absent until a pose is available.
    pub dead: Option<bool>,
    /// In `group.admin`: the server's owner, or made a member (permissions.cfg, the console).
    pub admin: bool,
    /// The portal account they signed in with: `account:<id>` among their identifiers, and
    /// the principal `identifier.account:<id>`.
    pub account: Option<String>,
    /// Their health as the server keeps it, in the game's units; absent until their game
    /// reported it.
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "direction", rename_all = "snake_case")]
pub enum Outbound {
    Log {
        resource: String,
        message: String,
    },
    /// A line for the log at debug level: something that went wrong for a resource without
    /// being its script's error, such as a failed HTTP request.
    Debug {
        resource: String,
        message: String,
    },
    Drop {
        player: u64,
        reason: String,
    },
    Teleport {
        player: u64,
        coords: [f32; 3],
    },
    /// Put the player in the world here; the server shows them once their game confirms.
    Spawn {
        player: u64,
        position: [f32; 3],
        heading: f32,
    },
    /// Take the player out of the world until they are spawned again.
    Despawn {
        player: u64,
    },
    /// A rule for fights between players (`SetWeaponDamage`, `SetFriendlyFire`,
    /// `SetPlayerTeam`, `AddSafeZone`, `RemoveSafeZone`), and the resource that set it: its
    /// rules go when it stops.
    Fight {
        resource: String,
        rule: FightRule,
    },
    /// `Command.Run`: run as `resource.<name>`, if its ACEs allow; with a `player`, run as
    /// that player (what they typed in the resource's page).
    Command {
        resource: String,
        line: String,
        player: Option<u64>,
    },
    /// What a command's handler returned: the answer to whoever ran it. Player 0 is the console
    /// (and a resource's `Command.Run`): the server prints it. A player's goes to
    /// `Command.OnReply`.
    Reply {
        resource: String,
        player: u64,
        text: String,
    },
    /// `Nui.Send`: hand `data` to the resource's page in the player's game (-1: all).
    NuiMessage {
        target: i64,
        resource: String,
        data: serde_json::Value,
    },
    /// `Nui.SetFocus`: give the resource's page the player's keyboard, and mouse.
    NuiFocus {
        target: i64,
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// `player.Native`: run the native `hash` in the player's game (-1: everyone's). `id` 0:
    /// no answer is wanted; otherwise `Runtime::native_result` takes it.
    Native {
        target: i64,
        id: u64,
        hash: u64,
        args: Vec<serde_json::Value>,
        /// The resource whose script asked.
        resource: String,
    },
    /// A rule or an order for explosions, projectiles and fire (`crate::blasts`).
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
    /// Give the player's game an in-game function of the resource.
    Define {
        target: u64,
        resource: String,
        function: romevi_session::packet::Function,
    },
    /// The resource stopped: every game forgets its in-game functions and their runs.
    Forget {
        resource: String,
    },
    /// Run an in-game function (its hash, or a name of ROME VI's own) in the player's game.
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
    /// `player:GetProfile`: ask the portal for these fields of the player's profile;
    /// `Runtime::profile_result` takes the answer for `id`.
    Profile {
        player: u64,
        id: u64,
        fields: Vec<String>,
        /// The resource whose script asked.
        resource: String,
    },
}

/// The game an in-game function runs in: how its natives get there.
pub trait Game: Send + Sync {
    /// Run the native registered as `hash` with arguments in the wire's form
    /// (`romevi_session::natives::prepare`), for a script of `resource`; what it returned.
    fn invoke(
        &self,
        resource: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String>;
}

#[derive(Default)]
pub(crate) struct State {
    pub tasks: Vec<Task>,
    pub outgoing: VecDeque<Outbound>,
    pub players: Vec<ScriptPlayer>,
    pub now: Duration,
    pub commands: BTreeMap<String, (Function, bool)>,
    pub specs: BTreeMap<String, crate::CommandSpec>,
    /// Hooks registered since the server last read them.
    pub hooks: Vec<Hook>,
    /// The Discord presence this resource set, by player (`-1`: everyone; presence.rs).
    pub presence: BTreeMap<i64, crate::Presence>,
    /// Natives sent to a player's game whose answer a script waits for, by call id.
    pub natives: BTreeMap<u64, crate::natives::Waiting>,
    /// `player:GetProfile` calls waiting for the portal's answer, by call id (profiles.rs).
    pub profiles: BTreeMap<u64, crate::profiles::Asking>,
    /// The resource's in-game functions and their runs (server), ingame/server.rs.
    pub functions: crate::ingame::server::Functions,
    /// Its HTTP requests (server), http.rs.
    pub http: crate::http::Requests,
    /// `Timer.After` and `Timer.Every` (classes.rs).
    pub timers: Vec<crate::classes::TimerEntry>,
    pub next_timer: u64,
    /// `Event.Emit`: each event's name and its values, until the next tick delivers them.
    pub emitted: VecDeque<(String, mlua::Table)>,
    /// How many handlers the resource has, by hook id (`Player.OnDied`, `event bank:paid`).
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

/// What prepares each resource's Lua before its scripts run ([`Runtime::also_configure`]).
type Initializer = Arc<dyn Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync>;

pub struct Runtime {
    pub(crate) resources: BTreeMap<String, Resource>,
    pub(crate) exports: ExportRegistry,
    budget: Arc<std::sync::atomic::AtomicUsize>,
    initializer: Option<Initializer>,
    /// More initializers, run after it in the order they were added ([`Runtime::also_configure`]).
    initializers: Vec<Initializer>,
    tick_cursor: usize,
    stopped_outgoing: Vec<Outbound>,
    pub errors: VecDeque<String>,
    convars: Convars,
    /// Who may do what (ACEs), for `player:IsAllowed` and the like.
    aces: crate::ace::Aces,
    /// Players whose games take in-game functions (ingame/server.rs).
    pub(crate) joined: BTreeSet<u64>,
    /// What server scripts' HTTP requests may do (http.rs).
    pub(crate) http_limits: crate::http::Limits,
    /// The running resources in the order they started: the order hooks run in.
    pub(crate) order: Vec<String>,
    /// The time of the last tick.
    pub(crate) now: Duration,
    /// When `Server.OnTick` last fired.
    pub(crate) last_tick: Option<Duration>,
    /// The players as the server last told them ([`Runtime::set_players`]): a resource that
    /// starts sees them from its first line.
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
            budget: Arc::new(std::sync::atomic::AtomicUsize::new(
                crate::sandbox::INSTRUCTIONS,
            )),
            initializer: None,
            initializers: Vec::new(),
            tick_cursor: 0,
            stopped_outgoing: Vec::new(),
            errors: VecDeque::new(),
            convars: Convars::default(),
            aces: crate::ace::Aces::default(),
            joined: BTreeSet::new(),
            http_limits: crate::http::Limits::default(),
            order: Vec::new(),
            now: Duration::ZERO,
            last_tick: None,
            players: Mutex::default(),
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

    pub fn configure(
        &mut self,
        initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static,
    ) {
        self.initializer = Some(Arc::new(initialize));
    }

    /// Another initializer, run after the one of [`Runtime::configure`] (which replaces only its
    /// own): each part of the server adds the primitives of its classes.
    pub fn also_configure(
        &mut self,
        initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static,
    ) {
        self.initializers.push(Arc::new(initialize));
    }

    pub fn start(&mut self, bundle: &CachedResource) -> mlua::Result<()> {
        let name = &bundle.info.name;
        romevi_session::resource::check_name(name).map_err(mlua::Error::external)?;
        if self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource already started"));
        }
        let manifest = Manifest::parse(
            bundle
                .files
                .get("manifest.lua")
                .ok_or_else(|| mlua::Error::runtime("the resource has no manifest.lua"))?,
        )
        .map_err(mlua::Error::external)?;
        let resource = Resource::bare(Sandbox::with_budget(Arc::clone(&self.budget))?);
        let initialized = (|| {
            {
                // Who is here, and the time, before any of its scripts runs.
                let mut state = resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                state.players.clone_from(
                    &*self
                        .players
                        .lock()
                        .map_err(|error| mlua::Error::runtime(error.to_string()))?,
                );
                state.now = self.now;
            }
            crate::output::install(&resource, name)?;
            crate::exports::register(&resource, name, &self.exports)?;
            crate::http::setup(&resource, self.http_limits)?;
            crate::classes::install(
                &resource,
                crate::classes::Context {
                    name,
                    bundle,
                    convars: Arc::clone(&self.convars),
                    aces: Arc::clone(&self.aces),
                    exports: self.exports.clone(),
                    budget: Arc::clone(&self.budget),
                },
            )?;
            // Each initializer is one part of `P`: none may replace another's names.
            let lua = &resource.vm.lua;
            if let Some(initialize) = &self.initializer {
                crate::classes::part(lua, "Runtime::configure's initializer", || {
                    initialize(name, lua)
                })?;
            }
            for (i, initialize) in self.initializers.iter().enumerate() {
                let owner = format!("Runtime::also_configure's initializer {}", i + 1);
                crate::classes::part(lua, &owner, || initialize(name, lua))?;
            }
            crate::classes::load(&resource)?;
            let loaded = install_require(&resource, (&manifest, bundle), name)?;
            let scripts = manifest
                .scripts
                .iter()
                .filter_map(|path| {
                    let text = String::from_utf8(bundle.files.get(path)?.clone()).ok()?;
                    Some((path.clone(), text))
                })
                .collect();
            crate::ingame::server::open(&resource, scripts)?;
            resource
                .state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .functions
                .joined
                .clone_from(&self.joined);
            for path in &manifest.scripts {
                let bytes = bundle
                    .files
                    .get(path)
                    .ok_or_else(|| mlua::Error::runtime(format!("missing script {path}")))?;
                // An earlier script required it: it ran then, and does not run again.
                if loaded.contains_key(path.as_str())? {
                    continue;
                }
                loaded.set(path.as_str(), true)?;
                crate::classes::exec(
                    &resource,
                    bytes,
                    (&format!("@{name}/{path}"), path),
                    &loaded,
                )?;
            }
            let warnings = crate::ingame::server::finish(&resource, name)?;
            let mut state = resource
                .state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            for warning in warnings {
                state.outgoing.push_back(Outbound::Log {
                    resource: name.clone(),
                    message: format!("warning: {warning}"),
                });
            }
            Ok::<(), mlua::Error>(())
        })();
        if let Err(error) = initialized {
            if let Err(cleanup) = self.exports.remove(name) {
                self.record(format!("{name} startup cleanup: {cleanup}"));
            }
            return Err(error);
        }
        self.resources.insert(name.clone(), resource);
        self.order.push(name.clone());
        self.started(name);
        Ok(())
    }

    pub fn stop(&mut self, name: &str) -> mlua::Result<()> {
        if !self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource is not running"));
        }
        self.stopping(name);
        self.stop_functions(name);
        self.order.retain(|running| running != name);
        let drained: mlua::Result<()> = (|| {
            if let Some(resource) = self.resources.remove(name) {
                let mut state = resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                self.stopped_outgoing.extend(state.outgoing.drain(..));
                if self.stopped_outgoing.len() > 256 {
                    self.stopped_outgoing.truncate(256);
                    self.record("resource stop event limit".into());
                }
                drop(state);
            }
            Ok(())
        })();
        let removed = self.exports.remove(name);
        drained.and(removed)
    }

    pub fn names(&self) -> Vec<String> {
        self.resources.keys().cloned().collect()
    }

    /// The players the server lists for scripts: every running resource's, and those a resource
    /// that starts later sees from its first line.
    pub fn set_players(&self, players: &[ScriptPlayer]) {
        if let Ok(mut kept) = self.players.lock() {
            *kept = players.to_vec();
        }
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                state.players = players.to_vec();
                // A player who left takes their presence with them.
                state.presence.retain(|target, _| {
                    *target == crate::presence::EVERYONE
                        || players.iter().any(|p| i64::try_from(p.id) == Ok(*target))
                });
            }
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

    pub fn tick(&mut self, now: Duration, budget: Duration) {
        let started = Instant::now();
        // Answers first: a thread that awaits one goes on in this tick.
        self.deliver_http();
        self.before_tick(now);
        let mut errors = Vec::new();
        let names = self.names();
        let mut processed = 0;
        for offset in 0..names.len() {
            if started.elapsed() >= budget {
                break;
            }
            let name = &names[(self.tick_cursor + offset) % names.len()];
            let Some(resource) = self.resources.get(name) else {
                continue;
            };
            for error in crate::classes::tick_timers(resource, name) {
                errors.push(error);
            }
            for error in crate::scheduler::tick(resource, (now, started + budget)) {
                errors.push(crate::failure::in_handler(name, "thread", &error));
            }
            errors.extend(crate::classes::unhandled_rejections(resource, name));
            processed += 1;
        }
        if !names.is_empty() {
            self.tick_cursor = (self.tick_cursor + processed) % names.len();
        }
        for error in errors {
            self.record(error);
        }
        self.expire_natives(now);
        self.expire_profiles(now);
    }

    pub fn drain(&mut self) -> Vec<Outbound> {
        let mut output = std::mem::take(&mut self.stopped_outgoing);
        for resource in self.resources.values() {
            if let Ok(mut state) = resource.state.lock() {
                output.extend(state.outgoing.drain(..));
            }
        }
        output
    }

    pub(crate) fn record(&mut self, error: String) {
        if let Some(at) = error.find(crate::failure::QUIET) {
            // A thread that waited on a player who left: one line in the debug log (1.8).
            let resource = error.split('/').next().unwrap_or_default().to_owned();
            let message = error[at + crate::failure::QUIET.len()..]
                .lines()
                .next()
                .unwrap_or_default();
            if self.stopped_outgoing.len() < 256 {
                self.stopped_outgoing.push(Outbound::Debug {
                    resource,
                    message: format!("a waiting thread ended: {message}"),
                });
            }
            return;
        }
        if self.errors.len() == 64 {
            self.errors.pop_front();
        }
        self.errors.push_back(error);
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        for name in self.names() {
            if let Err(error) = self.stop(&name) {
                eprintln!("resource {name} teardown failed: {error}");
            }
        }
    }
}

/// `require(name)`: one of the resource's scripts, run once; what it returned. Returns the table
/// of the scripts that ran (or are running), by path, with what each returned (`true` for
/// nothing): the resource's start runs its `scripts` through it too, so a script that an earlier
/// one required does not run again, and requiring a script that already ran gives its value, as
/// Lua's `package.loaded` does.
fn install_require(
    resource: &Resource,
    input: (&Manifest, &CachedResource),
    name: &str,
) -> mlua::Result<Table> {
    let files: BTreeMap<String, Vec<u8>> = input
        .0
        .scripts
        .iter()
        .filter_map(|path| input.1.files.get(path).map(|b| (path.clone(), b.clone())))
        .collect();
    let cache = resource.vm.lua.create_table()?;
    let loaded = cache.clone();
    let owner = name.to_owned();
    resource.vm.lua.globals().set(
        "require",
        resource.vm.lua.create_function(move |lua, name: String| {
            let path = if name.ends_with(".lua") {
                name
            } else {
                format!("{}.lua", name.replace('.', "/"))
            };
            if let Some(value) = cache.get::<Option<Value>>(path.as_str())? {
                return Ok(value);
            }
            let bytes = files.get(&path).ok_or_else(|| {
                mlua::Error::runtime("require is limited to declared resource scripts")
            })?;
            cache.set(path.as_str(), true)?;
            let result = lua
                .load(bytes)
                .set_mode(mlua::ChunkMode::Text)
                .set_name(format!("@{owner}/{path}"))
                .eval::<Value>();
            match result {
                Ok(Value::Nil) => Ok(Value::Boolean(true)),
                Ok(value) => {
                    cache.set(path, value.clone())?;
                    Ok(value)
                }
                Err(error) => {
                    cache.raw_remove(path)?;
                    Err(error)
                }
            }
        })?,
    )?;
    Ok(loaded)
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use romevi_session::resource::{ResourceInfo, cache::version_hash};
    fn bundle(name: &str, script: &str) -> CachedResource {
        let files = BTreeMap::from([
            ("manifest.lua".into(), b"script 'main.lua'".to_vec()),
            ("main.lua".into(), script.as_bytes().to_vec()),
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
    fn runtime_drop_releases_cross_vm_export_callbacks() {
        let mut runtime = Runtime::new();
        runtime
            .start(&bundle(
                "provider",
                r#"
            local callback
            Resource.Export('Object',function() return {
                add=function(a,b) return a+b end,
                register=function(fn) callback=fn end,
                fire=function(value) return callback(value) end
            } end)
        "#,
            ))
            .unwrap();
        runtime
            .start(&bundle(
                "consumer",
                r#"
            local object=Resource.Import('provider').Object()
            object.register(function(value) return object.add(value,1) end)
            assert(object.fire(4)==5)
            Resource.Export('Call',function() return object.fire(10) end)
        "#,
            ))
            .unwrap();
        let weak = runtime
            .resources
            .values()
            .map(|resource| resource.vm.lua.weak())
            .collect::<Vec<_>>();
        drop(runtime);
        assert!(
            weak.iter().all(|lua| lua.try_upgrade().is_none()),
            "stopped runtime retained Lua VMs through export/callback cycles"
        );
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

    #[test]
    fn provider_stop_releases_vm_and_cached_proxy_returns_error() {
        let mut runtime = Runtime::new();
        runtime
            .start(&bundle(
                "provider",
                "Resource.Export('Object',function() return {value=function() return 7 end} end)",
            ))
            .unwrap();
        runtime
            .start(&bundle(
                "consumer",
                r#"
            local p=Resource.Import('provider').Object()
            Resource.Export('Check',function()
                local ok,err=pcall(p.value)
                assert(not ok and tostring(err):find('export resource stopped',1,true))
                return ok
            end)
        "#,
            ))
            .unwrap();
        let weak = runtime.resources["provider"].vm.lua.weak();
        runtime.stop("provider").unwrap();
        assert!(
            weak.try_upgrade().is_none(),
            "consumer's cached export kept stopped provider alive"
        );
        runtime
            .start(&bundle(
                "probe",
                "assert(not Resource.Import('consumer').Check())",
            ))
            .unwrap();
    }
    #[test]
    fn failed_initializer_unregisters_and_releases_vm() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let mut runtime = Runtime::new();
        runtime.configure(move |_, lua| {
            capture.lock().unwrap().push(lua.weak());
            Err(mlua::Error::runtime("fixture initialization failure"))
        });
        assert!(runtime.start(&bundle("failed", "")).is_err());
        assert!(runtime.names().is_empty());
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .all(|lua| lua.try_upgrade().is_none()),
            "failed initialization retained the exported VM"
        );
        runtime.configure(|_, _| Ok(()));
        runtime
            .start(&bundle(
                "failed",
                "Resource.Export('Value',function() return 1 end)",
            ))
            .unwrap();
    }
    #[test]
    fn stopping_local_handlers_and_tasks_releases_vm_after_stop_event() {
        let stopped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let capture = Arc::clone(&stopped);
        let mut runtime = Runtime::new();
        runtime.configure(move |_, lua| {
            let capture = Arc::clone(&capture);
            lua.globals().set(
                "record_stop",
                lua.create_function(move |_, ()| {
                    capture.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                })?,
            )
        });
        runtime
            .start(&bundle(
                "local_handlers",
                r#"
            Resource.OnStopping(function(name) if name=='local_handlers' then record_stop() end end)
            Event.On('unused',function() return true end)
            Thread.Create(function() while true do Thread.Wait(1000) end end)
            Command.Register('unused',function() end)
        "#,
            ))
            .unwrap();
        let weak = runtime.resources["local_handlers"].vm.lua.weak();
        runtime.stop("local_handlers").unwrap();
        assert_eq!(stopped.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(weak.try_upgrade().is_none());
        runtime
            .start(&bundle(
                "local_handlers",
                "Resource.OnStopping(function() record_stop() end)",
            ))
            .unwrap();
        drop(runtime);
        assert_eq!(
            stopped.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "runtime drop skipped onResourceStop"
        );
    }
}

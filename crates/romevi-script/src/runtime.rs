use crate::{exports::ExportRegistry, manifest::Manifest, sandbox::Sandbox, scheduler::Task};
use mlua::{Function, LuaSerdeExt, MultiValue, Value};
use romevi_session::resource::{Event, cache::CachedResource};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

/// Variables the server sets (server.cfg `set`, the console) and resources read with
/// `GetConvar`. One store for every resource.
pub type Convars = Arc<RwLock<BTreeMap<String, String>>>;

/// What a resource hooked into: an event handler, a network event or a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookKind {
    Event,
    NetEvent,
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    pub resource: String,
    pub kind: HookKind,
    pub name: String,
}

/// An event the runtime handed to resources, and how many handlers took it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatched {
    pub event: String,
    pub source: Option<u64>,
    pub handlers: usize,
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Client,
    Server,
}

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
    /// What `GetPlayerIdentifiers` returns: `account:<portal id>`, then `romevi:<profile>`.
    /// The account comes first, so that `GetPlayerIdentifier(player, 0)` is the one to save
    /// data under.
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
    Server(Event),
    Client {
        target: i64,
        event: Event,
    },
    Local(Event),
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
    /// A server resource's `ExecuteCommand`: run as `resource.<name>`, if its ACEs allow;
    /// with a `player`, run as that player (what they typed in the resource's page).
    Command {
        resource: String,
        line: String,
        player: Option<u64>,
    },
    /// `SendNUIMessage`: hand `data` to the resource's page in the player's game (-1: all).
    NuiMessage {
        target: i64,
        resource: String,
        data: serde_json::Value,
    },
    /// `SetNuiFocus`: give the resource's page the player's keyboard, and mouse.
    NuiFocus {
        target: i64,
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// `InvokeNative`: run the native `hash` in the player's game (-1: everyone's). `id` 0:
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
    /// What a `RegisterNUICallback` handler answered the page with.
    NuiReply {
        player: u64,
        id: u64,
        status: u16,
        body: serde_json::Value,
    },
    /// In a game: a script took its page's callback `name` (`RegisterNUICallback`), so the
    /// page's calls to it are the game's to answer.
    NuiCallback {
        resource: String,
        name: String,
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
    /// `task:send(data)`.
    Send {
        player: u64,
        resource: String,
        task: u64,
        data: serde_json::Value,
    },
    /// `task:cancel()`.
    Cancel {
        player: u64,
        resource: String,
        task: u64,
    },
    /// `GetPlayerProfile`: ask the portal for these fields of the player's profile;
    /// `Runtime::profile_result` takes the answer for `id`.
    Profile {
        player: u64,
        id: u64,
        fields: Vec<String>,
        /// The resource whose script asked.
        resource: String,
    },
}

/// The game a client-side script runs in: how its natives get there.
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
    pub handlers: BTreeMap<String, Vec<Function>>,
    pub net: BTreeSet<String>,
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
    /// What the resource's page may call (`RegisterNUICallback`), by name.
    pub nui: BTreeMap<String, Function>,
    /// Natives sent to a player's game whose answer a script waits for, by call id.
    pub natives: BTreeMap<u64, crate::natives::Waiting>,
    /// `GetPlayerProfile` calls waiting for the portal's answer, by call id (profiles.rs).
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
    /// The commands `Command.Register` registered (their handlers run as threads).
    pub modern: BTreeSet<String>,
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

/// `CancelEvent()`: a handler refuses what the event it handles announces (the server events
/// that ask, such as `romevi:enteringVehicle`); `WasEventCanceled()`: whether one did.
fn install_cancel(
    lua: &mlua::Lua,
    canceled: &Arc<std::sync::atomic::AtomicBool>,
) -> mlua::Result<()> {
    use std::sync::atomic::Ordering;
    let flag = Arc::clone(canceled);
    lua.globals().set(
        "CancelEvent",
        lua.create_function(move |_, ()| {
            flag.store(true, Ordering::Release);
            Ok(())
        })?,
    )?;
    let flag = Arc::clone(canceled);
    lua.globals().set(
        "WasEventCanceled",
        lua.create_function(move |_, ()| Ok(flag.load(Ordering::Acquire)))?,
    )
}

/// What prepares each resource's Lua before its scripts run ([`Runtime::also_configure`]).
type Initializer = Arc<dyn Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync>;

pub struct Runtime {
    pub(crate) resources: BTreeMap<String, Resource>,
    pub(crate) exports: ExportRegistry,
    side: Side,
    budget: Arc<std::sync::atomic::AtomicUsize>,
    initializer: Option<Initializer>,
    /// More initializers, run after it in the order they were added ([`Runtime::also_configure`]).
    initializers: Vec<Initializer>,
    tick_cursor: usize,
    stopped_outgoing: Vec<Outbound>,
    pub errors: VecDeque<String>,
    convars: Convars,
    /// Who may do what (ACEs), for `IsPlayerAceAllowed` and the like.
    aces: crate::ace::Aces,
    /// Events handed to resources since the server last read them (the newest kept).
    dispatched: VecDeque<Dispatched>,
    /// Players whose games take in-game functions (ingame/server.rs).
    pub(crate) joined: BTreeSet<u64>,
    /// A handler of the event being handed out called `CancelEvent()`.
    canceled: Arc<std::sync::atomic::AtomicBool>,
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

impl Runtime {
    pub fn new(side: Side) -> Self {
        Self {
            resources: BTreeMap::new(),
            exports: ExportRegistry::default(),
            side,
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
            dispatched: VecDeque::new(),
            joined: BTreeSet::new(),
            canceled: Arc::default(),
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

    /// The events handed out since the last call.
    pub fn dispatched(&mut self) -> Vec<Dispatched> {
        self.dispatched.drain(..).collect()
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

    pub fn start(
        &mut self,
        bundle: &CachedResource,
        game: Option<Arc<dyn Game>>,
    ) -> mlua::Result<()> {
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
        let resource = Resource::bare(match self.side {
            Side::Server => Sandbox::with_budget(Arc::clone(&self.budget))?,
            // A server's code in a player's game: the narrow sandbox.
            Side::Client => Sandbox::for_game(Arc::clone(&self.budget))?,
        });
        let initialized = (|| {
            // Who is here, before any of its scripts runs.
            resource
                .state
                .lock()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?
                .players
                .clone_from(
                    &*self
                        .players
                        .lock()
                        .map_err(|error| mlua::Error::runtime(error.to_string()))?,
                );
            crate::api::install(
                &resource,
                (name, self.side),
                game,
                Arc::clone(&self.convars),
                Arc::clone(&self.aces),
            )?;
            crate::exports::install(&resource, name, self.exports.clone())?;
            crate::scheduler::install(&resource)?;
            if self.side == Side::Server {
                crate::http::install(&resource, self.http_limits)?;
            }
            install_cancel(&resource.vm.lua, &self.canceled)?;
            if self.side == Side::Server {
                resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?
                    .now = self.now;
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
            }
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
            if self.side == Side::Server {
                crate::classes::load(&resource)?;
            }
            // `require` is the server's: in a game a resource runs the scripts its
            // manifest lists and nothing else.
            if self.side == Side::Server {
                install_require(&resource, (&manifest, bundle))?;
                let scripts = manifest
                    .shared_scripts
                    .iter()
                    .chain(&manifest.server_scripts)
                    .chain(&manifest.client_scripts)
                    .filter_map(|path| {
                        let bytes = bundle.files.get(path)?;
                        let text = String::from_utf8(source(&manifest, bytes).into_owned()).ok()?;
                        Some((path.clone(), text))
                    })
                    .collect();
                crate::ingame::server::install(&resource, name, scripts)?;
                resource
                    .state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?
                    .functions
                    .joined
                    .clone_from(&self.joined);
            }
            install_files(&resource, name, bundle)?;
            let scripts = manifest.shared_scripts.iter().chain(match self.side {
                Side::Client => &manifest.client_scripts,
                Side::Server => &manifest.server_scripts,
            });
            for path in scripts {
                let bytes = bundle
                    .files
                    .get(path)
                    .ok_or_else(|| mlua::Error::runtime(format!("missing script {path}")))?;
                let (text, chunk) = (source(&manifest, bytes), format!("@{name}/{path}"));
                match self.side {
                    Side::Server => crate::classes::exec(&resource, &text, &chunk)?,
                    Side::Client => resource.vm.exec(&text, &chunk)?,
                }
            }
            if self.side == Side::Server {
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
        self.dispatch(
            &Event::new("onResourceStart", vec![serde_json::json!(name)])
                .map_err(mlua::Error::external)?,
            None,
        );
        self.started(name);
        Ok(())
    }

    pub fn stop(&mut self, name: &str) -> mlua::Result<()> {
        if !self.resources.contains_key(name) {
            return Err(mlua::Error::runtime("resource is not running"));
        }
        self.stopping(name);
        self.dispatch(
            &Event::new("onResourceStop", vec![serde_json::json!(name)])
                .map_err(mlua::Error::external)?,
            None,
        );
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

    pub fn dispatch(&mut self, event: &Event, source: Option<u64>) {
        self.emit(event, source, source.is_some());
    }

    pub fn lifecycle(&mut self, event: &Event, source: u64) {
        self.emit(event, Some(source), false);
    }

    /// Hand a server event to the resources' handlers as [`Runtime::lifecycle`] does, where a
    /// handler may refuse what it announces with `CancelEvent()`; whether one did.
    /// Whether any running resource handles event `name`: a cancellable event nobody listens
    /// to need not be raised.
    pub fn listens(&self, name: &str) -> bool {
        self.resources.values().any(|resource| {
            resource
                .state
                .lock()
                .is_ok_and(|state| state.handlers.get(name).is_some_and(|h| !h.is_empty()))
        })
    }

    pub fn lifecycle_cancellable(&mut self, event: &Event, source: u64) -> bool {
        use std::sync::atomic::Ordering;
        self.canceled.store(false, Ordering::Release);
        self.emit(event, Some(source), false);
        self.canceled.swap(false, Ordering::AcqRel)
    }

    fn emit(&mut self, event: &Event, source: Option<u64>, network: bool) {
        let mut errors = Vec::new();
        let mut handled = 0;
        for (name, resource) in &self.resources {
            let handlers = match resource.state.lock() {
                Ok(state) if !network || state.net.contains(&event.name) => {
                    state.handlers.get(&event.name).cloned().unwrap_or_default()
                }
                _ => continue,
            };
            handled += handlers.len();
            for handler in handlers {
                let result = (|| {
                    resource
                        .vm
                        .lua
                        .globals()
                        .set("source", source.unwrap_or(0))?;
                    let args = event
                        .args
                        .iter()
                        .map(|arg| crate::api::to_lua(&resource.vm.lua, arg))
                        .collect::<mlua::Result<MultiValue>>()?;
                    let thread = resource.vm.lua.create_thread(handler)?;
                    resource.vm.resume(&thread, args)?;
                    if thread.status() == mlua::ThreadStatus::Resumable {
                        return Err(mlua::Error::runtime(
                            "event handlers must schedule Wait in CreateThread",
                        ));
                    }
                    Ok(())
                })();
                // Clear source even when the handler errors.
                if let Err(error) = resource.vm.lua.globals().set("source", 0) {
                    errors.push(format!("{name}: {error}"));
                }
                if let Err(error) = result {
                    errors.push(crate::failure::in_handler(name, &event.name, &error));
                }
            }
        }
        if self.dispatched.len() == RECORD_LIMIT {
            self.dispatched.pop_front();
        }
        self.dispatched.push_back(Dispatched {
            event: event.name.clone(),
            source,
            handlers: handled,
        });
        for error in errors {
            self.record(error);
        }
    }

    /// A player's page called `fetch('https://<resource>/<name>')`: run the resource's
    /// callback with the body and a function that answers. A page that calls what nobody
    /// registered is answered 404, and one whose handler fails, 500.
    pub fn nui_callback(
        &mut self,
        resource: &str,
        name: &str,
        (player, id): (u64, u64),
        body: &serde_json::Value,
    ) {
        // `Nui.OnCallback` first (nui.rs), then the old `RegisterNUICallback`.
        if self.nui_hook(resource, name, (player, id), body) {
            return;
        }
        let Some(running) = self.resources.get(resource) else {
            return;
        };
        let handler = running
            .state
            .lock()
            .ok()
            .and_then(|state| state.nui.get(name).cloned());
        let answer = |status: u16, body: serde_json::Value| {
            if let Ok(mut state) = running.state.lock()
                && state.outgoing.len() < 256
            {
                state.outgoing.push_back(Outbound::NuiReply {
                    player,
                    id,
                    status,
                    body,
                });
            }
        };
        let Some(handler) = handler else {
            answer(404, serde_json::json!({"error": "no such callback"}));
            return;
        };
        let lua = &running.vm.lua;
        let answered = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let result = (|| {
            let state = Arc::clone(&running.state);
            let once = Arc::clone(&answered);
            let reply = lua.create_function(move |lua, value: Value| {
                if once.swap(true, std::sync::atomic::Ordering::AcqRel) {
                    return Ok(());
                }
                let body: serde_json::Value = lua.from_value(value)?;
                let mut state = state
                    .lock()
                    .map_err(|error| mlua::Error::runtime(error.to_string()))?;
                if state.outgoing.len() >= 256 {
                    return Err(mlua::Error::runtime("outgoing limit"));
                }
                state.outgoing.push_back(Outbound::NuiReply {
                    player,
                    id,
                    status: 200,
                    body,
                });
                Ok(())
            })?;
            lua.globals().set("source", player)?;
            let thread = lua.create_thread(handler)?;
            let args =
                MultiValue::from_iter([crate::api::to_lua(lua, body)?, Value::Function(reply)]);
            running.vm.resume(&thread, args)?;
            if thread.status() == mlua::ThreadStatus::Resumable {
                return Err(mlua::Error::runtime(
                    "NUI callbacks must schedule Wait in CreateThread (and may answer from there)",
                ));
            }
            Ok(())
        })();
        let mut errors = Vec::new();
        if let Err(error) = lua.globals().set("source", 0) {
            errors.push(format!("{resource}: {error}"));
        }
        if let Err(error) = result {
            if !answered.swap(true, std::sync::atomic::Ordering::AcqRel) {
                answer(500, serde_json::json!({"error": "the callback failed"}));
            }
            errors.push(crate::failure::in_handler(
                resource,
                &format!("nui callback {name}"),
                &error,
            ));
        }
        for error in errors {
            self.record(error);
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

/// A script as it is compiled: a legacy resource's may be written in CfxLua.
fn source<'a>(manifest: &Manifest, bytes: &'a [u8]) -> std::borrow::Cow<'a, [u8]> {
    match std::str::from_utf8(bytes) {
        Ok(text) if manifest.legacy_client_scripts => {
            std::borrow::Cow::Owned(crate::cfxlua::preprocess(text).into_bytes())
        }
        _ => std::borrow::Cow::Borrowed(bytes),
    }
}

/// `LoadResourceFile(resource, path)`: a file of this resource as text, or nil. Only the
/// resource's own files, and on a player's game only the ones it was sent.
fn install_files(resource: &Resource, name: &str, bundle: &CachedResource) -> mlua::Result<()> {
    let files = bundle.files.clone();
    let owner = name.to_owned();
    resource.vm.lua.globals().set(
        "LoadResourceFile",
        resource
            .vm
            .lua
            .create_function(move |lua, (resource, path): (String, String)| {
                if resource != owner {
                    return Ok(Value::Nil);
                }
                let path = path.trim_start_matches("./").replace('\\', "/");
                match files.get(&path) {
                    Some(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
                    None => Ok(Value::Nil),
                }
            })?,
    )
}

fn install_require(resource: &Resource, input: (&Manifest, &CachedResource)) -> mlua::Result<()> {
    let files: BTreeMap<String, Vec<u8>> = input
        .0
        .shared_scripts
        .iter()
        .chain(&input.0.client_scripts)
        .chain(&input.0.server_scripts)
        .filter_map(|path| {
            input
                .1
                .files
                .get(path)
                .map(|bytes| (path.clone(), source(input.0, bytes).into_owned()))
        })
        .collect();
    let cache = resource.vm.lua.create_table()?;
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
                .set_name(format!("@{path}"))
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
    )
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
    // phase 6: delete with the old API (a hook that asks, such as `Vehicle.OnEntering`, refuses
    // by returning false: romevi-server's resources tests)
    #[test]
    fn a_handler_may_cancel_what_an_event_asks() {
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    "garage",
                    r#"
            AddEventHandler('romevi:enteringVehicle', function(data)
                if data.seat == -1 and source == 2 then CancelEvent() end
            end)
            AddEventHandler('romevi:enteringVehicle', function(data)
                seen = WasEventCanceled()
            end)
        "#,
                ),
                None,
            )
            .unwrap();
        let asking = |seat: i64| {
            Event::new(
                "romevi:enteringVehicle",
                vec![serde_json::json!({"vehicle": 1048576, "seat": seat})],
            )
            .unwrap()
        };
        assert!(runtime.lifecycle_cancellable(&asking(-1), 2));
        assert!(!runtime.lifecycle_cancellable(&asking(0), 2));
        assert!(!runtime.lifecycle_cancellable(&asking(-1), 3));
        // A cancellation does not outlive its event.
        runtime.lifecycle(&asking(-1), 2);
        assert!(!runtime.lifecycle_cancellable(&asking(0), 2));
    }

    #[test]
    fn identifiers_put_the_portal_account_first() {
        let mut runtime = Runtime::new(Side::Server);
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
            .start(
                &bundle(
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
                ),
                None,
            )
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
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    "provider",
                    r#"
            Resource.Export('Nothing', function(given, inside) return NULL, { inner = NULL, seen = given == nil and inside.inner == nil } end)
        "#,
                ),
                None,
            )
            .unwrap();
        // mlua's `null` placeholder, as a value could still carry it into a script.
        runtime.resources["provider"]
            .vm
            .lua
            .globals()
            .set("NULL", Value::NULL)
            .unwrap();
        runtime
            .start(
                &bundle(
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
                ),
                None,
            )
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

    // phase 6: delete with the old API (the API's form is the test above; a hook's null
    // fields are romevi-server's)
    #[test]
    fn a_json_null_is_nil_in_events_callbacks_and_exports() {
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    "provider",
                    r#"
            exports('nothing', function(given, inside) return NULL, { inner = NULL, seen = given == nil and inside.inner == nil } end)
        "#,
                ),
                None,
            )
            .unwrap();
        // mlua's `null` placeholder, as a value could still carry it into a script.
        runtime.resources["provider"]
            .vm
            .lua
            .globals()
            .set("NULL", Value::NULL)
            .unwrap();
        runtime
            .start(
                &bundle(
                    "feed",
                    r#"
            AddEventHandler('romevi:playerDied', function(death)
                died = {
                    killer = death.killer == nil,
                    truthy = death.killer and true or false,
                    inner = death.extra.inner == nil,
                    third = death.extra.list[3],
                }
            end)
            AddEventHandler('relayed', function(first, rest)
                relayed = first == nil and rest.inner == nil and rest.kept == 1
            end)
            RegisterNUICallback('picked', function(body, reply)
                picked = body.choice == nil
                reply({})
            end)
            RegisterCommand('relay', function()
                TriggerEvent('relayed', nil, { inner = nil, kept = 1 })
                local value, table = exports.provider:nothing(NULL, { inner = NULL })
                exported = value == nil and table.inner == nil and table.seen
            end, false)
        "#,
                ),
                None,
            )
            .unwrap();
        runtime.resources["feed"]
            .vm
            .lua
            .globals()
            .set("NULL", Value::NULL)
            .unwrap();
        runtime.lifecycle(
            &Event::new(
                "romevi:playerDied",
                vec![serde_json::json!({
                    "killer": null,
                    "weapon": 5,
                    "extra": {"inner": null, "list": [1, null, 3]},
                })],
            )
            .unwrap(),
            1,
        );
        runtime.nui_callback(
            "feed",
            "picked",
            (1, 7),
            &serde_json::json!({"choice": null}),
        );
        runtime.command(0, "relay", true).unwrap();
        // A local event goes out with the rest, and the host hands it to the resources.
        for outbound in runtime.drain() {
            if let Outbound::Local(event) = outbound {
                runtime.dispatch(&event, None);
            }
        }
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        let lua = &runtime.resources["feed"].vm.lua;
        let read = |code: &str| lua.load(code).eval::<Value>().unwrap();
        assert_eq!(
            lua.load("return died.killer, died.truthy, died.inner, died.third")
                .eval::<(bool, bool, bool, i64)>()
                .unwrap(),
            (true, false, true, 3)
        );
        for global in [
            "return relayed",
            "return picked",
            "return exported",
            "return GetPlayerName(99) == nil",
        ] {
            assert_eq!(read(global), Value::Boolean(true), "{global}");
        }
    }
    #[test]
    fn runtime_drop_releases_cross_vm_export_callbacks() {
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    "provider",
                    r#"
            local callback
            Resource.Export('Object',function() return {
                add=function(a,b) return a+b end,
                register=function(fn) callback=fn end,
                fire=function(value) return callback(value) end
            } end)
        "#,
                ),
                None,
            )
            .unwrap();
        runtime
            .start(
                &bundle(
                    "consumer",
                    r#"
            local object=Resource.Import('provider').Object()
            object.register(function(value) return object.add(value,1) end)
            assert(object.fire(4)==5)
            Resource.Export('Call',function() return object.fire(10) end)
        "#,
                ),
                None,
            )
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
        let mut runtime = Runtime::new(Side::Server);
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
                ),
                None,
            )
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
            -- The player as a Player; the other words as written.
            assert(got[1] == 3 and got[2] == '40', 'args without options')
            assert(got[3] == true and got[4] == 'fell', 'options')
            assert(got[5] == 'hi' and got[6] == 'fallback' and got[7] == 7, 'settings')
            assert(got[8], 'the console is no player')
        "#,
                ),
                None,
            )
            .unwrap();
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    // phase 6: delete with the old API (the API's form is the test above)
    #[test]
    fn described_commands_options_convars_and_hooks() {
        let mut runtime = Runtime::new(Side::Server);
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
            AddEventHandler('ping', function() end)
            RegisterNetEvent('core:hello')
            got = nil
            RegisterCommand('heal', function(source, args, raw, options)
                got = { args[1], args[2], options.silent, options.reason, GetConvar('greeting', 'x'),
                        GetConvar('missing', 'fallback'), GetConvarInt('missing', 7) }
                exports('got', function() return got end)
            end, true, {
                help = 'Heal a player',
                params = { { name = 'player', type = 'player' }, { name = 'amount', type = 'number', optional = true } },
                options = { { name = 'silent' }, { name = 'reason', value = 'text' } },
            })
            RegisterCommand('plain', function() end, false)
        "#,
                ),
                None,
            )
            .unwrap();
        let hooks = runtime.hooks();
        assert_eq!(
            hooks
                .iter()
                .map(|h| (h.kind, h.name.as_str()))
                .collect::<Vec<_>>(),
            [
                (HookKind::Event, "ping"),
                (HookKind::NetEvent, "core:hello"),
                (HookKind::Command, "heal"),
                (HookKind::Command, "plain")
            ]
        );
        assert!(runtime.hooks().is_empty(), "read once");
        let commands = runtime.commands();
        assert_eq!(commands.len(), 2);
        assert_eq!(
            commands[0].spec.as_ref().unwrap().usage("heal"),
            "heal <player> [amount] [--silent] [--reason <text>]"
        );
        assert!(commands[0].restricted && commands[1].spec.is_none());
        runtime.set_players(&[ScriptPlayer {
            id: 3,
            name: "Ana".into(),
            identifier: None,
            coords: None,
            dead: None,
            admin: false,
            account: None,
            health: None,
        }]);
        let refused = runtime.command(0, "heal 9", true).unwrap_err();
        assert!(
            crate::refusal(&refused).is_some_and(|t| t.contains("usage: heal <player>")),
            "{refused}"
        );
        assert!(crate::refusal(&mlua::Error::runtime("restricted command")).is_none());
        runtime
            .command(0, "/heal 3 --silent 40 --reason fell", true)
            .unwrap();
        runtime
            .start(
                &bundle(
                    "probe",
                    r#"
            local got = exports.core:got()
            assert(got[1] == '3' and got[2] == '40', 'args without options')
            assert(got[3] == true and got[4] == 'fell', 'options')
            assert(got[5] == 'hi' and got[6] == 'fallback' and got[7] == 7, 'convars')
        "#,
                ),
                None,
            )
            .unwrap();
        runtime.dispatched();
        runtime.dispatch(&Event::new("ping", vec![]).unwrap(), None);
        assert_eq!(
            runtime.dispatched(),
            [Dispatched {
                event: "ping".into(),
                source: None,
                handlers: 1
            }]
        );
    }
    #[test]
    fn provider_stop_releases_vm_and_cached_proxy_returns_error() {
        let mut runtime = Runtime::new(Side::Server);
        runtime
            .start(
                &bundle(
                    "provider",
                    "Resource.Export('Object',function() return {value=function() return 7 end} end)",
                ),
                None,
            )
            .unwrap();
        runtime
            .start(
                &bundle(
                    "consumer",
                    r#"
            local p=Resource.Import('provider').Object()
            Resource.Export('Check',function()
                local ok,err=pcall(p.value)
                assert(not ok and tostring(err):find('export resource stopped',1,true))
                return ok
            end)
        "#,
                ),
                None,
            )
            .unwrap();
        let weak = runtime.resources["provider"].vm.lua.weak();
        runtime.stop("provider").unwrap();
        assert!(
            weak.try_upgrade().is_none(),
            "consumer's cached export kept stopped provider alive"
        );
        runtime
            .start(
                &bundle("probe", "assert(not Resource.Import('consumer').Check())"),
                None,
            )
            .unwrap();
    }
    #[test]
    fn failed_initializer_unregisters_and_releases_vm() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let capture = Arc::clone(&seen);
        let mut runtime = Runtime::new(Side::Server);
        runtime.configure(move |_, lua| {
            capture.lock().unwrap().push(lua.weak());
            Err(mlua::Error::runtime("fixture initialization failure"))
        });
        assert!(runtime.start(&bundle("failed", ""), None).is_err());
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
            .start(
                &bundle("failed", "Resource.Export('Value',function() return 1 end)"),
                None,
            )
            .unwrap();
    }
    #[test]
    fn stopping_local_handlers_and_tasks_releases_vm_after_stop_event() {
        let stopped = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let capture = Arc::clone(&stopped);
        let mut runtime = Runtime::new(Side::Server);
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
            .start(
                &bundle(
                    "local_handlers",
                    r#"
            Resource.OnStopping(function(name) if name=='local_handlers' then record_stop() end end)
            Event.On('unused',function() return true end)
            Thread.Create(function() while true do Thread.Wait(1000) end end)
            Command.Register('unused',function() end)
        "#,
                ),
                None,
            )
            .unwrap();
        let weak = runtime.resources["local_handlers"].vm.lua.weak();
        runtime.stop("local_handlers").unwrap();
        assert_eq!(stopped.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(weak.try_upgrade().is_none());
        runtime
            .start(
                &bundle(
                    "local_handlers",
                    "Resource.OnStopping(function() record_stop() end)",
                ),
                None,
            )
            .unwrap();
        drop(runtime);
        assert_eq!(
            stopped.load(std::sync::atomic::Ordering::SeqCst),
            2,
            "runtime drop skipped onResourceStop"
        );
    }
}

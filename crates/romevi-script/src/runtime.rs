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

#[derive(Clone, Debug)] pub struct ScriptPlayer { pub id: u64, pub name: String, pub identifier: Option<String>, pub coords: Option<[f32; 3]>, pub dead: Option<bool>, pub admin: bool, pub account: Option<String>, pub health: Option<f32> } // B-g §1.1 ScriptPlayer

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
} // B-g stub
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)] #[serde(tag = "direction", rename_all = "snake_case")] pub enum Outbound { Log { resource: String, message: String }, Debug { resource: String, message: String }, Drop { player: u64, reason: String }, Teleport { player: u64, coords: [f32; 3] }, Spawn { player: u64, position: [f32; 3], heading: f32 }, Despawn { player: u64 }, Fight { resource: String, rule: FightRule }, Command { resource: String, line: String, player: Option<u64> }, Reply { resource: String, player: u64, text: String }, NuiMessage { target: i64, resource: String, data: serde_json::Value }, NuiFocus { target: i64, resource: String, focus: bool, cursor: bool }, Native { target: i64, id: u64, hash: u64, args: Vec<serde_json::Value>, resource: String }, Blast { resource: String, blast: crate::blasts::Blast }, NuiReply { player: u64, id: u64, status: u16, body: serde_json::Value }, Define { target: u64, resource: String, function: romevi_session::packet::Function }, Forget { resource: String }, Run { player: u64, resource: String, task: u64, function: String, args: Vec<serde_json::Value> }, Send { player: u64, resource: String, task: u64, data: serde_json::Value }, Cancel { player: u64, resource: String, task: u64 }, Profile { player: u64, id: u64, fields: Vec<String>, resource: String } } // B-g §1.2 Outbound
pub trait Game: Send + Sync { fn invoke(&self, resource: &str, hash: u64, args: Vec<serde_json::Value>) -> Result<Vec<serde_json::Value>, String>; } // B-g §1.3 Game
#[derive(Default)] pub(crate) struct State { pub tasks: Vec<Task>, pub outgoing: VecDeque<Outbound>, pub players: Vec<ScriptPlayer>, pub now: Duration, pub commands: BTreeMap<String, (Function, bool)>, pub specs: BTreeMap<String, crate::CommandSpec>, pub hooks: Vec<Hook>, pub presence: BTreeMap<i64, crate::Presence>, pub natives: BTreeMap<u64, crate::natives::Waiting>, pub profiles: BTreeMap<u64, crate::profiles::Asking>, pub functions: crate::ingame::server::Functions, pub http: crate::http::Requests, pub timers: Vec<crate::classes::TimerEntry>, pub next_timer: u64, pub emitted: VecDeque<(String, mlua::Table)>, pub listening: BTreeMap<String, i64> } // B-g §1.4 State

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
} // B-g stub
pub(crate) struct Resource { pub vm: Sandbox, pub state: Arc<Mutex<State>> } // B-g §1.5 Resource

impl Resource {
    /// A resource with nothing installed yet.
    pub(crate) fn bare(vm: Sandbox) -> Self {
        Self {
            vm,
            state: Arc::default(),
        }
    }
} // B-g stub

pub struct Runtime { pub(crate) resources: BTreeMap<String, Resource>, pub(crate) exports: ExportRegistry, pub errors: VecDeque<String>, convars: Convars, aces: crate::ace::Aces, pub(crate) joined: BTreeSet<u64>, pub(crate) http_limits: crate::http::Limits, pub(crate) order: Vec<String>, pub(crate) now: Duration, pub(crate) last_tick: Option<Duration> } // B-g §1.6 Runtime
impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

impl Runtime { // B-g stub
    pub fn new() -> Self { todo!("B-g §1.7 new") }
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

    pub fn configure(&mut self, initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static) { todo!("B-g §1.8 configure") }
    pub fn also_configure(&mut self, initialize: impl Fn(&str, &mlua::Lua) -> mlua::Result<()> + Send + Sync + 'static) { todo!("B-g §1.9 also_configure") }

    pub fn start(&mut self, bundle: &CachedResource) -> mlua::Result<()> { todo!("B-g §1.10 start") }
    pub fn stop(&mut self, name: &str) -> mlua::Result<()> { todo!("B-g §1.11 stop") }
    pub fn names(&self) -> Vec<String> { todo!("B-g §1.12 names") }
    pub fn set_players(&self, players: &[ScriptPlayer]) { todo!("B-g §1.13 set_players") }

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
        } // B-g stub
        (!merged.is_empty()).then_some(merged)
    } // B-g stub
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

    pub fn tick(&mut self, now: Duration, budget: Duration) { todo!("B-g §1.15 tick") }
    pub fn drain(&mut self) -> Vec<Outbound> { todo!("B-g §1.16 drain") }
    pub(crate) fn record(&mut self, error: String) { todo!("B-g §1.17 record") }
} // B-g stub
#[cfg(test)] // B-g stub
mod lifecycle_tests { // B-g stub
    use super::*; // B-g stub
    use romevi_session::resource::{ResourceInfo, cache::version_hash};
    fn bundle(name: &str, script: &str) -> CachedResource { todo!("B-g §10.1 bundle") }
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

    #[test] // B-g stub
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

} // B-g stub

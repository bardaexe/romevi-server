// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `Interaction`, `Menu`, `Dialog` and the notices (`P.ui`, for
//! `romevi-script`'s `api/interaction.lua`, `menu.lua`, `dialog.lua` and `notice.lua`), and the
//! world as the registry sees it ([`Live`]). The registry itself is `crate::world::gameui`.
//!
//! Every primitive answers as the Lua files expect: a value, or `nil` (or `false`) and a word
//! (`gone`, `dead`, `not-spawned`, `too-far`, `unsupported`, `limit`...).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::ui::{Row, Target};
use serde::Deserialize;

use crate::app::Hub;
use crate::world::gameui::{Anchor, EntityView, PlayerView, Refused, Registry, Spec, View};

/// The registry and the players as it last saw them.
#[derive(Default)]
pub(super) struct UiState {
    pub registry: Registry,
    pub players: BTreeMap<u64, PlayerView>,
}

pub(super) type Ui = Arc<Mutex<UiState>>;

pub(super) fn lock(ui: &Ui) -> MutexGuard<'_, UiState> {
    ui.lock().unwrap_or_else(|e| e.into_inner())
}

/// The world for the registry: the players as last refreshed, the entities as the server has
/// them now.
pub(super) struct Live<'a> {
    pub players: &'a BTreeMap<u64, PlayerView>,
    pub world: Option<Arc<Hub>>,
}

impl View for Live<'_> {
    fn player(&self, id: u64) -> Option<PlayerView> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: u32) -> Option<EntityView> {
        let world = self.world.as_ref()?;
        world.with_entity(EntityId::new(u64::from(id))?, |entity| EntityView {
            position: entity.position(),
            bucket: entity.bucket,
        })
    }
    fn players(&self) -> Vec<u64> {
        self.players.keys().copied().collect()
    }
}

/// The players as the registry sees them, from what resources see of them, whether they are
/// spawned, and the world (their bucket, their vehicle).
pub(super) fn refresh(
    state: &mut UiState,
    players: &BTreeMap<u64, ScriptPlayer>,
    spawned: impl Fn(u64) -> bool,
    world: Option<&Hub>,
) {
    state.players = players
        .values()
        .map(|player| {
            let id = PlayerId::new(player.id);
            (
                player.id,
                PlayerView {
                    position: player.coords,
                    alive: player.dead != Some(true),
                    spawned: spawned(player.id),
                    bucket: world.and_then(|w| w.player_bucket(id)).unwrap_or(0),
                    in_vehicle: world.is_some_and(|w| w.vehicle_of(id).is_some()),
                },
            )
        })
        .collect();
}

/// `interaction_limit` and `interaction_resource_limit`.
pub(super) fn limits(world: Option<&Hub>) -> (usize, usize) {
    let read = |name: &str| {
        world?
            .convars
            .read()
            .ok()
            .and_then(|convars| convars.get(name)?.trim().parse::<usize>().ok())
    };
    (
        read("interaction_limit").unwrap_or(crate::world::gameui::DEFAULT_LIMIT),
        read("interaction_resource_limit").unwrap_or(crate::world::gameui::DEFAULT_RESOURCE_LIMIT),
    )
}

/// An interaction as `interaction.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpecIn {
    target: Target,
    label: String,
    #[serde(default)]
    hold: u32,
    radius: f32,
    enabled: bool,
    #[serde(default)]
    visible_to: Option<Vec<u64>>,
    #[serde(default)]
    bucket: Option<u32>,
    facing: bool,
    on_foot: bool,
}

impl From<SpecIn> for Spec {
    fn from(spec: SpecIn) -> Self {
        Spec {
            target: spec.target,
            label: spec.label,
            hold: spec.hold,
            radius: spec.radius,
            enabled: spec.enabled,
            visible_to: spec.visible_to.map(|ids| ids.into_iter().collect()),
            bucket: spec.bucket,
            facing: spec.facing,
            on_foot: spec.on_foot,
        }
    }
}

/// Where a menu hangs, as `menu.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum AtIn {
    Position([f32; 3]),
    Entity(u32),
    Player(u64),
    Interaction(u32),
}

impl From<AtIn> for Anchor {
    fn from(at: AtIn) -> Self {
        match at {
            AtIn::Position(position) => Anchor::Position(position),
            AtIn::Entity(id) => Anchor::Entity(id),
            AtIn::Player(id) => Anchor::Player(id),
            AtIn::Interaction(id) => Anchor::Interaction(id),
        }
    }
}

/// A sequence from Lua, empty for an empty table (which reads as a map).
fn list<T: for<'de> Deserialize<'de>>(lua: &Lua, value: Value) -> mlua::Result<Vec<T>> {
    match &value {
        Value::Table(table) if table.raw_len() == 0 => Ok(Vec::new()),
        _ => lua.from_value(value),
    }
}

fn spec(lua: &Lua, value: Value) -> mlua::Result<Spec> {
    let Value::Table(table) = &value else {
        return Err(mlua::Error::runtime("an interaction is a table"));
    };
    // An empty visibleTo is a list (nobody), not a map.
    let visible: Option<Vec<u64>> = match table.get::<Value>("visibleTo")? {
        Value::Nil => None,
        visible => Some(list(lua, visible)?),
    };
    table.set("visibleTo", Value::Nil)?;
    let mut spec: Spec = lua.from_value::<SpecIn>(value)?.into();
    spec.visible_to = visible.map(|ids| ids.into_iter().collect());
    Ok(spec)
}

fn answer<T>(result: Result<T, Refused>) -> (Option<T>, Option<&'static str>) {
    match result {
        Ok(value) => (Some(value), None),
        Err(why) => (None, Some(why)),
    }
}

/// `true`, or `false` and why.
fn done(result: Result<(), Refused>) -> (bool, Option<&'static str>) {
    match result {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// `P.ui` for resource `name`.
pub(super) fn install(runtime: &mut Runtime, ui: Ui, world: Option<Weak<Hub>>) {
    runtime.also_configure(move |name, lua| {
        let Ok(p) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let table = lua.create_table()?;
        primitives(name, lua, &table, &ui, world.as_ref())?;
        p.set("ui", table)
    });
}

/// Run `f` on the registry with the world as it is now.
fn with<T>(
    ui: &Ui,
    world: Option<&Weak<Hub>>,
    f: impl FnOnce(&mut Registry, &Live, Option<&Hub>) -> T,
) -> T {
    let shared = world.and_then(Weak::upgrade);
    let mut state = lock(ui);
    let UiState { registry, players } = &mut *state;
    let live = Live {
        players,
        world: shared.clone(),
    };
    f(registry, &live, shared.as_deref())
}

fn primitives(
    name: &str,
    lua: &Lua,
    t: &Table,
    ui: &Ui,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let resource = name.to_owned();
    // `function!([ui, world, resource] "name", |lua, args: Types| body)`: the body sees the three
    // by the names given.
    macro_rules! function {
        ([$ui:ident, $world:ident, $resource:ident] $name:literal, |$lua:ident, $args:tt : $ty:ty| $body:expr) => {{
            let (shared_ui, shared_world, own) = (Arc::clone(ui), world.cloned(), resource.clone());
            t.set(
                $name,
                lua.create_function(move |$lua, $args: $ty| {
                    let ($ui, $world, $resource) =
                        (&shared_ui, shared_world.as_ref(), own.as_str());
                    let _ = (&$ui, &$world, &$resource);
                    $body
                })?,
            )?;
        }};
    }

    // Interactions.
    function!([ui, world, resource] "interactionCreate", |lua, value: Value| {
        let spec = spec(lua, value)?;
        Ok(answer(with(ui, world, |registry, _, shared| {
            registry.create(resource, spec, limits(shared))
        })))
    });
    function!([ui, world, resource] "interactionUpdate", |lua, (id, value): (u32, Value)| {
        let spec = spec(lua, value)?;
        Ok(with(ui, world, |registry, _, _| {
            registry.update(resource, id, spec)
        }))
    });
    function!(
        [ui, world, resource] "interactionEnableFor",
        |_lua, (id, player, enabled): (u32, u64, Option<bool>)| {
            Ok(with(ui, world, |registry, _, _| {
                registry.enable_for(resource, id, player, enabled)
            }))
        }
    );
    function!([ui, world, resource] "interactionExists", |_lua, id: u32| {
        Ok(with(ui, world, |registry, _, _| {
            registry.exists(id, Some(resource))
        }))
    });
    function!([ui, world, resource] "interactionDelete", |_lua, id: u32| {
        Ok(with(ui, world, |registry, _, _| registry.delete(resource, id)))
    });
    function!([ui, world, resource] "interactionPosition", |_lua, id: u32| {
        Ok(with(ui, world, |registry, live, _| {
            registry.position_of(live, id)
        })
        .map(|[x, y, z]| vec![x, y, z]))
    });

    // Menus.
    function!([ui, world, resource] "menuId", |_lua, (): ()| {
        Ok(with(ui, world, |registry, _, _| registry.new_menu_id()))
    });
    function!(
        [ui, world, resource] "menuOpen",
        |lua, (player, menu, title, rows, highlight, at): (u64, u32, String, Value, u32, Value)| {
            let rows: Vec<Row> = list(lua, rows)?;
            let at: Option<Anchor> = match at {
                Value::Nil => None,
                at => Some(lua.from_value::<AtIn>(at)?.into()),
            };
            Ok(answer(with(ui, world, |registry, live, _| {
                registry.open_menu(live, resource, player, menu, &title, rows, highlight, at)
            })))
        }
    );
    function!([ui, world, resource] "menuRows", |lua, (player, menu, rows): (u64, u32, Value)| {
        let rows: Vec<Row> = list(lua, rows)?;
        Ok(with(ui, world, |registry, _, _| {
            registry.menu_rows(player, menu, rows)
        }))
    });
    function!(
        [ui, world, resource] "menuClose",
        |_lua, (player, menu, reason): (Option<u64>, u32, String)| {
            let reason = match reason.as_str() {
                "deleted" => "deleted",
                _ => "script",
            };
            Ok(with(ui, world, |registry, _, _| {
                registry.close_menu(player, menu, reason)
            }))
        }
    );
    function!([ui, world, resource] "menuOf", |_lua, player: u64| {
        Ok(with(ui, world, |registry, _, _| {
            registry
                .menu_of(player)
                .map(|(owner, menu)| (owner.to_owned(), menu))
                .unzip()
        }))
    });
    function!([ui, world, resource] "menuPlayers", |_lua, menu: u32| {
        Ok(with(ui, world, |registry, _, _| registry.menu_players(menu)))
    });

    // Dialogs.
    function!(
        [ui, world, resource] "dialogAsk",
        |lua, (player, title, text, choices, timeout): (u64, String, String, Value, Option<u64>)| {
            let choices: Vec<String> = list(lua, choices)?;
            Ok(answer(with(ui, world, |registry, live, _| {
                registry.ask(
                    live,
                    Instant::now(),
                    resource,
                    player,
                    &title,
                    &text,
                    &choices,
                    timeout.map(Duration::from_millis),
                )
            })))
        }
    );
    function!([ui, world, resource] "dialogClose", |_lua, player: u64| {
        Ok(with(ui, world, |registry, _, _| registry.close_dialog(player)))
    });

    // Notices and the objective line.
    function!(
        [ui, world, resource] "notify",
        |_lua, (player, kind, title, text, ms): (u64, String, String, String, Option<u32>)| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry.notify(live, Instant::now(), player, &kind, &title, &text, ms)
            })))
        }
    );
    function!(
        [ui, world, resource] "clearNotices",
        |_lua, (player, kind): (u64, Option<String>)| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry.clear_notices(live, player, kind.as_deref())
            })))
        }
    );
    function!([ui, world, resource] "objective", |_lua, (player, text): (u64, Option<String>)| {
        Ok(done(with(ui, world, |registry, live, _| {
            registry.objective(live, player, text.as_deref())
        })))
    });
    Ok(())
}

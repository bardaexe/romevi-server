// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own interactions, menus, dialogs and notices as the resources hold them: the
//! registry and the players it knows ([`UiState`]), the world as the registry sees it
//! ([`Live`]), and `P.ui` installed (its primitives are `api::interaction`). The registry itself
//! is `crate::world::gameui`.
//!
//! Every primitive answers as the Lua files expect: a value, or `nil` (or `false`) and a word
//! (`gone`, `dead`, `not-spawned`, `too-far`, `unsupported`, `limit`...).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use romevi_script::mlua::{self, Lua, Table};
use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::api::{
    characterswitcher, dialog, interaction, menu, notice, pauseentry, pausemenu, pausepage,
};
use crate::app::Hub;
use crate::world::entities::{Entity, distance};
use crate::world::gameui::pause;
use crate::world::gameui::{EntityView, Nearby, PlayerView, Refused, Registry, View};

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

/// An entity as the registry sees it.
fn seen(entity: &Entity) -> EntityView {
    EntityView {
        position: entity.position(),
        rotation: entity.body.unpack().map_or([0.0; 3], |body| body.rotation),
        bucket: entity.bucket,
    }
}

impl View for Live<'_> {
    fn player(&self, id: u64) -> Option<PlayerView> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: u32) -> Option<EntityView> {
        let world = self.world.as_ref()?;
        world.with_entity(EntityId::new(u64::from(id))?, seen)
    }
    fn near(&self, at: [f32; 3], radius: f32, bucket: u32) -> Vec<Nearby> {
        let Some(world) = self.world.as_ref() else {
            return Vec::new();
        };
        world.entities_near(at, radius, |entity| {
            (entity.bucket == bucket && distance(at, entity.position()) <= radius).then(|| Nearby {
                id: entity.id.get(),
                kind: entity.kind,
                model: entity.model,
                seen: seen(entity),
            })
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
                    heading: world
                        .and_then(|w| w.player_heading_and_velocity(id))
                        .map_or(0.0, |(heading, _)| heading),
                    alive: player.dead != Some(true),
                    spawned: spawned(player.id),
                    bucket: world.and_then(|w| w.player_bucket(id)).unwrap_or(0),
                    in_vehicle: world.is_some_and(|w| w.vehicle_of(id).is_some()),
                },
            )
        })
        .collect();
}

/// A setting that is a whole number, when the server has one set.
fn whole(world: Option<&Hub>, name: &str) -> Option<usize> {
    let convars = world?.convars.read().ok()?;
    convars.get(name)?.trim().parse().ok()
}

/// `interaction_limit` and `interaction_resource_limit`.
pub(super) fn limits(world: Option<&Hub>) -> (usize, usize) {
    (
        whole(world, "interaction_limit").unwrap_or(crate::world::gameui::DEFAULT_LIMIT),
        whole(world, "interaction_resource_limit")
            .unwrap_or(crate::world::gameui::DEFAULT_RESOURCE_LIMIT),
    )
}

/// `pause_page_limit` and `pause_page_resource_limit`.
pub(super) fn pause_limits(world: Option<&Hub>) -> (usize, usize) {
    (
        whole(world, pause::LIMIT).unwrap_or(pause::DEFAULT_LIMIT),
        whole(world, pause::RESOURCE_LIMIT).unwrap_or(pause::DEFAULT_RESOURCE_LIMIT),
    )
}

pub(super) fn answer<T>(result: Result<T, Refused>) -> (Option<T>, Option<&'static str>) {
    match result {
        Ok(value) => (Some(value), None),
        Err(why) => (None, Some(why)),
    }
}

/// `true`, or `false` and why.
pub(super) fn done(result: Result<(), Refused>) -> (bool, Option<&'static str>) {
    match result {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// The resources' game UI, with `P.ui` installed for each resource.
pub(super) fn installed(runtime: &mut Runtime, world: Option<Weak<Hub>>) -> Ui {
    let ui = Ui::default();
    install(runtime, Arc::clone(&ui), world);
    ui
}

/// `P.ui` for resource `name`.
fn install(runtime: &mut Runtime, ui: Ui, world: Option<Weak<Hub>>) {
    runtime.also_configure(move |name, lua| {
        let Ok(p) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let table = lua.create_table()?;
        let primitives = Primitives {
            lua,
            table: &table,
            ui: &ui,
            world: world.as_ref(),
            resource: name,
        };
        interaction::primitives(&primitives)?;
        menu::primitives(&primitives)?;
        dialog::primitives(&primitives)?;
        notice::primitives(&primitives)?;
        pausepage::primitives(&primitives)?;
        pauseentry::primitives(&primitives)?;
        pausemenu::primitives(&primitives)?;
        characterswitcher::primitives(&primitives)?;
        p.set("ui", table)
    });
}

/// What a class file adds to `P.ui` for one resource: each primitive is given the registry's
/// state, the world and the resource's name.
pub(super) struct Primitives<'a> {
    pub lua: &'a Lua,
    pub table: &'a Table,
    pub ui: &'a Ui,
    pub world: Option<&'a Weak<Hub>>,
    pub resource: &'a str,
}

impl Primitives<'_> {
    /// Add `P.ui[name]`: `body` is given the Lua state, the arguments, the registry's state, the
    /// world and the resource's name.
    pub(super) fn add<Arguments, Results>(
        &self,
        name: &str,
        body: impl Fn(&Lua, Arguments, &Ui, Option<&Weak<Hub>>, &str) -> mlua::Result<Results>
        + Send
        + 'static,
    ) -> mlua::Result<()>
    where
        Arguments: mlua::FromLuaMulti,
        Results: mlua::IntoLuaMulti,
    {
        let (ui, world, resource) = (
            Arc::clone(self.ui),
            self.world.cloned(),
            self.resource.to_owned(),
        );
        self.table.set(
            name,
            self.lua.create_function(move |lua, arguments: Arguments| {
                body(lua, arguments, &ui, world.as_ref(), &resource)
            })?,
        )
    }
}

/// Run `f` on the registry with the world as it is now.
pub(super) fn with<T>(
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

#[cfg(test)]
mod tests;

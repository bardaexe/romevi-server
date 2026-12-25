// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The particle effects as the resources hold them: the registry and the players it knows
//! ([`ParticlesState`]), the world as the registry sees it ([`Live`]), and `P.particles`
//! installed (its primitives are `api::particleeffect`). The registry itself is
//! `crate::world::particles`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use romevi_script::mlua::{self, Lua, Table};
use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::api::particleeffect;
use crate::app::Hub;
use crate::world::particles::{Particles, Problem, Seen, View};

/// The registry and the players as it last saw them.
#[derive(Default)]
pub(super) struct ParticlesState {
    pub registry: Particles,
    pub players: BTreeMap<PlayerId, Seen>,
    /// When the host last maintained the registry.
    pub maintained: Option<std::time::Instant>,
}

pub(super) type Shared = Arc<Mutex<ParticlesState>>;

pub(super) fn lock(particles: &Shared) -> MutexGuard<'_, ParticlesState> {
    particles.lock().unwrap_or_else(|e| e.into_inner())
}

/// The world for the registry: the players as last refreshed, the entities as the server has
/// them now.
pub(super) struct Live<'a> {
    pub players: &'a BTreeMap<PlayerId, Seen>,
    pub world: Option<Arc<Hub>>,
}

impl View for Live<'_> {
    fn players(&self) -> Vec<PlayerId> {
        self.players.keys().copied().collect()
    }
    fn player(&self, id: PlayerId) -> Option<Seen> {
        self.players.get(&id).copied()
    }
    fn entity(&self, id: EntityId) -> Option<([f32; 3], u32)> {
        let world = self.world.as_ref()?;
        world.with_entity(id, |entity| (entity.position(), entity.bucket))
    }
}

/// The players as the registry sees them: where resources see them, and their bucket.
pub(super) fn refresh(
    state: &mut ParticlesState,
    players: &BTreeMap<u64, ScriptPlayer>,
    world: Option<&Hub>,
) {
    state.players = players
        .values()
        .map(|player| {
            let id = PlayerId::new(player.id);
            let seen = Seen {
                bucket: world.and_then(|w| w.player_bucket(id)).unwrap_or(0),
                position: player.coords,
            };
            (id, seen)
        })
        .collect();
}

/// A value, or none and the registry's word for why not.
pub(super) fn answer<T>(result: Result<T, Problem>) -> (Option<T>, Option<&'static str>) {
    match result {
        Ok(value) => (Some(value), None),
        Err(why) => (None, Some(why.word())),
    }
}

/// A new registry, with `P.particles` installed for each resource.
pub(super) fn installed(runtime: &mut Runtime, world: Option<Weak<Hub>>) -> Shared {
    let particles = Shared::default();
    install(runtime, Arc::clone(&particles), world);
    particles
}

/// `P.particles` for each resource.
fn install(runtime: &mut Runtime, particles: Shared, world: Option<Weak<Hub>>) {
    runtime.also_configure(move |name, lua| {
        let Ok(p) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let table = lua.create_table()?;
        let primitives = Primitives {
            lua,
            table: &table,
            particles: &particles,
            world: world.as_ref(),
            resource: name,
        };
        particleeffect::primitives(&primitives)?;
        p.set("particles", table)
    });
}

/// What the class file adds to `P.particles` for one resource.
pub(super) struct Primitives<'a> {
    pub lua: &'a Lua,
    pub table: &'a Table,
    pub particles: &'a Shared,
    pub world: Option<&'a Weak<Hub>>,
    pub resource: &'a str,
}

/// What a primitive is given besides its arguments: the registry and the world, and the
/// resource's name.
pub(super) struct Call<'a> {
    pub particles: &'a Shared,
    pub world: Option<&'a Weak<Hub>>,
    pub resource: &'a str,
}

impl Call<'_> {
    /// Run `f` on the registry with the world as it is now.
    pub(super) fn with<T>(&self, f: impl FnOnce(&mut Particles, &Live) -> T) -> T {
        let shared = self.world.and_then(Weak::upgrade);
        let mut state = lock(self.particles);
        let ParticlesState {
            registry, players, ..
        } = &mut *state;
        let live = Live {
            players,
            world: shared,
        };
        f(registry, &live)
    }
}

impl Primitives<'_> {
    /// Add `P.particles[name]`: `body` is given the Lua state, the arguments and the [`Call`].
    pub(super) fn add<Arguments, Results>(
        &self,
        name: &str,
        body: impl Fn(&Lua, Arguments, &Call) -> mlua::Result<Results> + Send + 'static,
    ) -> mlua::Result<()>
    where
        Arguments: mlua::FromLuaMulti,
        Results: mlua::IntoLuaMulti,
    {
        let (particles, world, resource) = (
            Arc::clone(self.particles),
            self.world.cloned(),
            self.resource.to_owned(),
        );
        self.table.set(
            name,
            self.lua.create_function(move |lua, arguments: Arguments| {
                let call = Call {
                    particles: &particles,
                    world: world.as_ref(),
                    resource: &resource,
                };
                body(lua, arguments, &call)
            })?,
        )
    }
}

#[cfg(test)]
mod tests;

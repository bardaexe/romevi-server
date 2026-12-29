// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Blips and markers as the resources hold them: the registry and the players it knows
//! ([`MarksState`]), the world as the registry sees it ([`Live`]), and `P.marks` installed (its
//! primitives are `api::blip` and `api::marker`). The registry itself is `crate::world::marks`.
//!
//! Every primitive answers as the Lua files expect: a value, or `nil` (or `false`) and a word
//! (`gone`, `limit`, `state`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use romevi_script::mlua::{self, Lua, Table};
use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::api::{blip, marker};
use crate::app::Hub;
use crate::world::marks::{Marks, Problem, Seen, View};

/// The registry and the players as it last saw them.
#[derive(Default)]
pub(super) struct MarksState {
    pub registry: Marks,
    pub players: BTreeMap<PlayerId, Seen>,
}

pub(super) type Shared = Arc<Mutex<MarksState>>;

pub(super) fn lock(marks: &Shared) -> MutexGuard<'_, MarksState> {
    marks.lock().unwrap_or_else(|e| e.into_inner())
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

/// The players as the registry sees them, from what resources see of them, whether they are
/// spawned, and the world (their bucket).
pub(super) fn refresh(
    state: &mut MarksState,
    players: &BTreeMap<u64, ScriptPlayer>,
    spawned: impl Fn(u64) -> bool,
    world: Option<&Hub>,
) {
    state.players = players
        .values()
        .map(|player| {
            let id = PlayerId::new(player.id);
            let seen = Seen {
                bucket: world.and_then(|w| w.player_bucket(id)).unwrap_or(0),
                position: player.coords,
                active: spawned(player.id) && player.dead != Some(true),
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

/// `true`, or `false` and why.
pub(super) fn done(result: Result<(), Problem>) -> (bool, Option<&'static str>) {
    match result {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why.word())),
    }
}

/// The marks of a host's resources, with their primitives added to `runtime`.
pub(super) fn installed(runtime: &mut Runtime, world: Option<Weak<Hub>>) -> Shared {
    let marks = Shared::default();
    install(runtime, Arc::clone(&marks), world);
    marks
}

/// `P.marks` for resource `name`.
fn install(runtime: &mut Runtime, marks: Shared, world: Option<Weak<Hub>>) {
    runtime.also_configure(move |name, lua| {
        let Ok(p) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let table = lua.create_table()?;
        let primitives = Primitives {
            lua,
            table: &table,
            marks: &marks,
            world: world.as_ref(),
            resource: name,
        };
        blip::primitives(&primitives)?;
        marker::primitives(&primitives)?;
        p.set("marks", table)
    });
}

/// What a class file adds to `P.marks` for one resource.
pub(super) struct Primitives<'a> {
    pub lua: &'a Lua,
    pub table: &'a Table,
    pub marks: &'a Shared,
    pub world: Option<&'a Weak<Hub>>,
    pub resource: &'a str,
}

/// What a primitive is given besides its arguments: the registry and the world, and the
/// resource's name.
pub(super) struct Call<'a> {
    pub marks: &'a Shared,
    pub world: Option<&'a Weak<Hub>>,
    pub resource: &'a str,
}

impl Call<'_> {
    /// Run `f` on the registry with the world as it is now.
    pub(super) fn with<T>(&self, f: impl FnOnce(&mut Marks, &Live) -> T) -> T {
        let shared = self.world.and_then(Weak::upgrade);
        let mut state = lock(self.marks);
        let MarksState { registry, players } = &mut *state;
        let live = Live {
            players,
            world: shared,
        };
        f(registry, &live)
    }
}

impl Primitives<'_> {
    /// Add `P.marks[name]`: `body` is given the Lua state, the arguments and the [`Call`].
    pub(super) fn add<Arguments, Results>(
        &self,
        name: &str,
        body: impl Fn(&Lua, Arguments, &Call) -> mlua::Result<Results> + Send + 'static,
    ) -> mlua::Result<()>
    where
        Arguments: mlua::FromLuaMulti,
        Results: mlua::IntoLuaMulti,
    {
        let (marks, world, resource) = (
            Arc::clone(self.marks),
            self.world.cloned(),
            self.resource.to_owned(),
        );
        self.table.set(
            name,
            self.lua.create_function(move |lua, arguments: Arguments| {
                let call = Call {
                    marks: &marks,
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

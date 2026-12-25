// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `ParticleEffect` (`romevi-script/src/api/particleeffect.lua`): one-shots
//! played and loops started, changed, read and stopped in the registry
//! (`crate::world::particles`).

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};
use romevi_session::entity::EntityId;
use romevi_session::order::particles::Look;
use serde::{Deserialize, Serialize};

use crate::resources::particles::{Primitives, answer};
use crate::world::particles::{LookChange, NewLoop, OneShot, Place, Problem};

/// An effect as `particleeffect.lua` hands it over.
#[derive(Deserialize)]
struct SpecIn {
    asset: u32,
    name: u32,
    /// Where it plays or runs; on an entity, its offset from the entity's middle.
    #[serde(default)]
    position: [f32; 3],
    /// The shared entity a loop runs on.
    #[serde(default)]
    entity: Option<u64>,
    #[serde(default)]
    rotation: [f32; 3],
    scale: f32,
    alpha: f32,
    #[serde(default)]
    tint: Option<[f32; 3]>,
    #[serde(default)]
    bucket: Option<u32>,
}

/// A loop as `particleeffect.lua` reads it back.
#[derive(Serialize)]
struct StateOut {
    scale: f32,
    alpha: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    tint: Option<[f32; 3]>,
}

impl SpecIn {
    fn look(&self) -> Look {
        Look {
            scale: self.scale,
            alpha: self.alpha,
            tint: self.tint,
        }
    }

    fn one_shot(&self) -> OneShot {
        OneShot {
            asset: self.asset,
            name: self.name,
            position: self.position,
            rotation: self.rotation,
            look: self.look(),
            bucket: self.bucket,
        }
    }

    /// The loop it asks for; `Err` for an entity id that is none.
    fn looped(&self) -> Result<NewLoop, Problem> {
        let place = match self.entity {
            Some(id) => Place::On(EntityId::new(id).ok_or(Problem::Gone)?, self.position),
            None => Place::At(self.position),
        };
        Ok(NewLoop {
            asset: self.asset,
            name: self.name,
            place,
            rotation: self.rotation,
            look: self.look(),
            bucket: self.bucket,
        })
    }
}

/// A change of `key` (`scale`, `alpha` or `tint`, `false` for none) to `value`.
fn change(lua: &Lua, key: &str, value: Value) -> mlua::Result<LookChange> {
    Ok(match key {
        "scale" => LookChange::Scale(romevi_script::from_lua(lua, value)?),
        "alpha" => LookChange::Alpha(romevi_script::from_lua(lua, value)?),
        "tint" => LookChange::Tint(match value {
            Value::Nil | Value::Boolean(false) => None,
            value => Some(romevi_script::from_lua(lua, value)?),
        }),
        other => return Err(mlua::Error::runtime(format!("no effect field {other}"))),
    })
}

/// `ParticleEffect`'s primitives in `P.particles`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add("particlePlay", |lua, spec: Table, call| {
        let spec: SpecIn = romevi_script::from_lua(lua, Value::Table(spec))?;
        Ok(answer(call.with(|particles, live| {
            particles.play(live, spec.one_shot())
        })))
    })?;
    primitives.add("particleStart", |lua, spec: Table, call| {
        let spec: SpecIn = romevi_script::from_lua(lua, Value::Table(spec))?;
        Ok(answer(call.with(|particles, live| {
            particles.start(live, call.resource, spec.looped()?)
        })))
    })?;
    primitives.add(
        "particleSet",
        |lua, (id, key, value): (u32, String, Value), call| {
            let change = change(lua, &key, value)?;
            Ok(
                match call.with(|particles, _| particles.set(call.resource, id, change)) {
                    Ok(()) => (true, None),
                    Err(why) => (false, Some(why.word())),
                },
            )
        },
    )?;
    primitives.add("particleState", |lua, id: u32, call| {
        let found = call.with(|particles, _| {
            let look = particles.loop_of(call.resource, id)?.new.look;
            Some(StateOut {
                scale: look.scale,
                alpha: look.alpha,
                tint: look.tint,
            })
        });
        match found {
            Some(state) => lua.to_value(&state),
            None => Ok(Value::Nil),
        }
    })?;
    primitives.add("particleStop", |_lua, (id, at_once): (u32, bool), call| {
        Ok(call.with(|particles, _| particles.stop(call.resource, id, at_once)))
    })
}

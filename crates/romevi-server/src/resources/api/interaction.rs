// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Interaction` (`romevi-script/src/api/interaction.lua`): interactions
//! created, changed, enabled per player and deleted; and what `menu.lua` hands over.

use crate::resources::gameui::{Primitives, answer, limits, with};
use crate::world::gameui::{Anchor, Spec};
use romevi_script::mlua::{self, Lua, Value};
use romevi_session::gameui::Target;
use serde::Deserialize;

/// What an interaction is on, as `interaction.lua` hands it over: a model's key is a signed Lua
/// integer.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum TargetIn {
    Position([f32; 3]),
    Entity { id: u32, offset: [f32; 3] },
    Player { id: u64, offset: [f32; 3] },
    Model { model: i64, offset: [f32; 3] },
}

impl From<TargetIn> for Target {
    fn from(target: TargetIn) -> Self {
        match target {
            TargetIn::Position(position) => Target::Position(position),
            TargetIn::Entity { id, offset } => Target::Entity { id, offset },
            TargetIn::Player { id, offset } => Target::Player { id, offset },
            TargetIn::Model { model, offset } => Target::Model {
                model: model as u64,
                offset,
            },
        }
    }
}

/// An interaction as `interaction.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpecIn {
    target: TargetIn,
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
            target: spec.target.into(),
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
pub(super) enum AtIn {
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
pub(super) fn list<T: for<'de> Deserialize<'de>>(lua: &Lua, value: Value) -> mlua::Result<Vec<T>> {
    match &value {
        Value::Table(table) if table.is_empty() => Ok(Vec::new()),
        _ => romevi_script::from_lua(lua, value),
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
    let mut spec: Spec = romevi_script::from_lua::<SpecIn>(lua, value)?.into();
    spec.visible_to = visible.map(|ids| ids.into_iter().collect());
    Ok(spec)
}

/// `Interaction`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "interactionCreate",
        |lua, value: Value, ui, world, resource| {
            let spec = spec(lua, value)?;
            Ok(answer(with(ui, world, |registry, _, shared| {
                registry.create(resource, spec, limits(shared))
            })))
        },
    )?;
    primitives.add(
        "interactionUpdate",
        |lua, (id, value): (u32, Value), ui, world, resource| {
            let spec = spec(lua, value)?;
            Ok(with(ui, world, |registry, _, _| {
                registry.update(resource, id, spec)
            }))
        },
    )?;
    primitives.add(
        "interactionEnableFor",
        |_lua, (id, player, enabled): (u32, u64, Option<bool>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.enable_for(resource, id, player, enabled)
            }))
        },
    )?;
    primitives.add(
        "interactionLabelFor",
        |_lua, (id, player, label): (u32, u64, Option<String>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.label_for(resource, id, player, label.as_deref())
            }))
        },
    )?;
    primitives.add("interactionExists", |_lua, id: u32, ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.exists(id, Some(resource))
        }))
    })?;
    primitives.add("interactionDelete", |_lua, id: u32, ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.delete(resource, id)
        }))
    })?;
    primitives.add(
        "interactionPosition",
        |_lua, id: u32, ui, world, _resource| {
            Ok(with(ui, world, |registry, live, _| {
                registry.position_of(live, id)
            })
            .map(|[x, y, z]| vec![x, y, z]))
        },
    )?;
    Ok(())
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Interaction` (`romevi-script/src/api/interaction.lua`): interactions
//! created, changed, enabled per player, asked about again and deleted; and what `menu.lua` hands over.

use crate::resources::gameui::{Primitives, answer, limits, with};
use crate::world::gameui::{Anchor, Choice, Every, On, Spec};
use romevi_script::mlua::{self, Lua, Value};
use romevi_session::entity::Kind;
use romevi_session::gameui::Target;
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;
use std::marker::PhantomData;

/// What an interaction is on, as `interaction.lua` hands it over: a model's key is a signed Lua
/// integer.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum OnIn {
    Position([f32; 3]),
    Entity { id: u32, offset: [f32; 3] },
    Player { id: u64, offset: [f32; 3] },
    Model { model: i64, offset: [f32; 3] },
    Every { kind: EveryIn, offset: [f32; 3] },
    Area([f32; 3]),
}

/// The kinds of `Interaction.CreateOnEvery`, by their classes' names.
#[derive(Deserialize)]
enum EveryIn {
    Vehicle,
    Ped,
    Object,
    Player,
}

impl From<EveryIn> for Every {
    fn from(kind: EveryIn) -> Self {
        match kind {
            EveryIn::Vehicle => Every::Entity(Kind::Vehicle),
            EveryIn::Ped => Every::Entity(Kind::Ped),
            EveryIn::Object => Every::Entity(Kind::Object),
            EveryIn::Player => Every::Player,
        }
    }
}

impl From<OnIn> for On {
    fn from(on: OnIn) -> Self {
        On::One(match on {
            OnIn::Position(position) => Target::Position(position),
            OnIn::Entity { id, offset } => Target::Entity { id, offset },
            OnIn::Player { id, offset } => Target::Player { id, offset },
            OnIn::Model { model, offset } => Target::Model {
                model: model as u64,
                offset,
            },
            OnIn::Every { kind, offset } => {
                return On::Every {
                    kind: kind.into(),
                    offset,
                };
            }
            OnIn::Area(at) => return On::Area { at },
        })
    }
}

/// A list from Lua: an empty table reads as a map.
struct Listed<T>(Vec<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Listed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct List<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for List<T> {
            type Value = Listed<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a list")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut list = Vec::new();
                while let Some(item) = seq.next_element()? {
                    list.push(item);
                }
                Ok(Listed(list))
            }
            fn visit_map<A: MapAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
                Ok(Listed(Vec::new()))
            }
        }
        deserializer.deserialize_any(List(PhantomData))
    }
}

/// The players something is shown to, or none for everyone.
fn only(players: Option<Listed<u64>>) -> Option<BTreeSet<u64>> {
    players.map(|Listed(ids)| ids.into_iter().collect())
}

/// An option as `interaction.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChoiceIn {
    key: u32,
    id: String,
    label: String,
    #[serde(default)]
    description: String,
    hold: u32,
    radius: f32,
    enabled: bool,
    #[serde(default)]
    visible_to: Option<Listed<u64>>,
    on_foot: bool,
    asks: bool,
}

impl From<ChoiceIn> for Choice {
    fn from(option: ChoiceIn) -> Self {
        Choice {
            key: option.key,
            name: option.id,
            label: option.label,
            description: option.description,
            hold: option.hold,
            radius: option.radius,
            enabled: option.enabled,
            visible_to: only(option.visible_to),
            on_foot: option.on_foot,
            asks: option.asks,
        }
    }
}

/// An interaction as `interaction.lua` hands it over.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpecIn {
    on: OnIn,
    label: String,
    titled: bool,
    options: Listed<ChoiceIn>,
    enabled: bool,
    #[serde(default)]
    visible_to: Option<Listed<u64>>,
    #[serde(default)]
    bucket: Option<u32>,
    facing: bool,
}

impl From<SpecIn> for Spec {
    fn from(spec: SpecIn) -> Self {
        Spec {
            on: spec.on.into(),
            label: spec.label,
            titled: spec.titled,
            options: spec.options.0.into_iter().map(Choice::from).collect(),
            enabled: spec.enabled,
            visible_to: only(spec.visible_to),
            bucket: spec.bucket,
            facing: spec.facing,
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
    Ok(romevi_script::from_lua::<SpecIn>(lua, value)?.into())
}

/// `Interaction`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    for_players(primitives)?;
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

/// The primitives of `Interaction` about one player.
fn for_players(primitives: &Primitives) -> mlua::Result<()> {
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
    primitives.add(
        "interactionInArea",
        |_lua, (id, player, inside): (u32, u64, bool), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.in_area(resource, id, player, inside)
            }))
        },
    )?;
    primitives.add(
        "interactionAskAgain",
        |_lua, (id, player, option): (u32, Option<u64>, Option<u32>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.ask_again(resource, id, player, option)
            }))
        },
    )?;
    Ok(())
}

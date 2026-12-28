// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of the phone (`romevi-script/src/api/phone.lua`): `P.phone` for each
//! resource, over the registry of `crate::world::phone`. Every primitive answers as the Lua file
//! expects: a value, or `nil` (or `false`) and a word (`gone`, `off`, `unsupported`, `limit`,
//! `invalid`, `not-png`, `too-large`).

mod entries;
mod parts;

use std::sync::{Arc, Mutex, MutexGuard, Weak};

use romevi_script::Runtime;
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::world::phone::{AppSpec, Defaults, Mode, Refused, Registry, StockChange};

/// The registry, shared by the host and every resource's primitives.
pub(in crate::resources) type Phones = Arc<Mutex<Registry>>;

pub(in crate::resources) fn lock(phones: &Phones) -> MutexGuard<'_, Registry> {
    phones.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the `phone` game system is on for player `id` (on without the server's world).
pub(in crate::resources) fn on(world: Option<&Weak<Hub>>, id: u64) -> bool {
    world.and_then(Weak::upgrade).is_none_or(|hub| {
        hub.features_for(PlayerId::new(id))
            .switch("phone")
            .unwrap_or(true)
    })
}

/// The stock apps' switches (`phone_contacts`, `phone_app_<app>`) as they are now.
pub(in crate::resources) fn defaults(world: Option<&Weak<Hub>>) -> Defaults {
    let Some(hub) = world.and_then(Weak::upgrade) else {
        return Defaults::default();
    };
    let convars = hub.convars.read().ok();
    Defaults::read(|name| {
        convars
            .as_ref()
            .and_then(|c| c.get(name))
            .and_then(|value| crate::config::switch(value))
    })
}

/// `true`, or `false` and why.
fn done(result: Result<(), Refused>) -> (bool, Option<&'static str>) {
    match result {
        Ok(()) => (true, None),
        Err(why) => (false, Some(why)),
    }
}

/// What every primitive is given.
#[derive(Clone)]
pub(super) struct Context {
    pub phones: Phones,
    pub world: Option<Weak<Hub>>,
    pub resource: String,
}

impl Context {
    pub(super) fn registry(&self) -> MutexGuard<'_, Registry> {
        lock(&self.phones)
    }

    pub(super) fn on(&self, player: u64) -> bool {
        on(self.world.as_ref(), player)
    }

    /// Add `P.phone[name]`.
    pub(super) fn add<A, R>(
        &self,
        lua: &Lua,
        table: &Table,
        name: &str,
        body: impl Fn(&Lua, A, &Context) -> mlua::Result<R> + Send + 'static,
    ) -> mlua::Result<()>
    where
        A: mlua::FromLuaMulti,
        R: mlua::IntoLuaMulti,
    {
        let context = self.clone();
        table.set(
            name,
            lua.create_function(move |lua, args: A| body(lua, args, &context))?,
        )
    }
}

/// The phones of a new host, [`install`]ed in its `runtime`.
pub(in crate::resources) fn installed(runtime: &mut Runtime, world: Option<Weak<Hub>>) -> Phones {
    let phones = Phones::default();
    install(runtime, std::sync::Arc::clone(&phones), world);
    phones
}

/// `P.phone` for every resource.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    phones: Phones,
    world: Option<Weak<Hub>>,
) {
    runtime.also_configure(move |name, lua| {
        let Ok(p) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        let table = lua.create_table()?;
        let context = Context {
            phones: Arc::clone(&phones),
            world: world.clone(),
            resource: name.to_owned(),
        };
        primitives(lua, &table, &context)?;
        stock_primitives(lua, &table, &context)?;
        model_primitives(lua, &table, &context)?;
        parts::primitives(lua, &table, &context)?;
        parts::message_primitives(lua, &table, &context)?;
        parts::news_primitives(lua, &table, &context)?;
        entries::primitives(lua, &table, &context)?;
        entries::app_primitives(lua, &table, &context)?;
        p.set("phone", table)
    });
}

fn primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(lua, table, "supported", |_, player: u64, c| {
        Ok(done(c.registry().supported(c.on(player), player)))
    })?;
    context.add(lua, table, "state", |_, player: u64, c| {
        Ok(c.registry().state(player))
    })?;
    context.add(lua, table, "openApp", |lua, player: u64, c| {
        Ok(match c.registry().open_word(player) {
            Some(Ok(id)) => Value::Integer(i64::from(id)),
            Some(Err(word)) => Value::String(lua.create_string(&word)?),
            None => Value::Nil,
        })
    })?;
    context.add(
        lua,
        table,
        "addApp",
        |lua, (player, spec): (u64, Value), c| {
            let spec: AppSpec = romevi_script::from_lua(lua, spec)?;
            let on = c.on(player);
            Ok(match c.registry().add_app(on, player, &c.resource, spec) {
                Ok(id) => (Some(id), None),
                Err(why) => (None, Some(why)),
            })
        },
    )?;
    context.add(lua, table, "setApp", |lua, (id, spec): (u32, Value), c| {
        let spec: AppSpec = romevi_script::from_lua(lua, spec)?;
        Ok(done(c.registry().set_app(&c.resource, id, spec)))
    })?;
    context.add(lua, table, "removeApp", |_, id: u32, c| {
        Ok(c.registry().remove_app(&c.resource, id))
    })?;
    context.add(lua, table, "apps", |_, player: u64, c| {
        Ok(c.registry().apps_of(player, &c.resource))
    })?;
    context.add(lua, table, "appPlayer", |_, id: u32, c| {
        Ok(c.registry().player_of(&c.resource, id))
    })?;
    Ok(())
}

/// The phone the player takes out: `setModel(player, model?)`, `model(player)` and `models()`,
/// each model a 64-bit key as a Lua integer.
fn model_primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "setModel",
        |_, (player, model): (u64, Option<i64>), c| {
            let model = model.map(|key| key as u64);
            Ok(done(c.registry().set_model(player, &c.resource, model)))
        },
    )?;
    context.add(lua, table, "model", |_, player: u64, c| {
        Ok(c.registry().model(player).map(|key| key as i64))
    })?;
    context.add(lua, table, "models", |_, (): (), _| {
        Ok(romevi_session::phone::MODELS.map(|key| key as i64).to_vec())
    })?;
    Ok(())
}

/// The pictures and the stock apps.
fn stock_primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(lua, table, "pagePicture", |lua, path: String, c| {
        let path = path.trim_start_matches("./").replace('\\', "/");
        let picture = c.registry().page_picture(&c.resource, &path);
        picture.map(|png| lua.create_string(&*png)).transpose()
    })?;
    context.add(
        lua,
        table,
        "picture",
        |_, (player, name, png): (u64, String, mlua::String), c| {
            let on = c.on(player);
            Ok(done(c.registry().set_picture(
                on,
                player,
                &c.resource,
                &name,
                &png.as_bytes(),
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "stock",
        |_, (player, word, field, value): (u64, String, String, Value), c| {
            let change = match (field.as_str(), value) {
                ("mode", Value::Nil) => StockChange::Mode(None),
                ("mode", Value::String(mode)) => match Mode::parse(&mode.to_str()?) {
                    Some(mode) => StockChange::Mode(Some(mode)),
                    None => return Ok((false, Some(crate::world::phone::INVALID))),
                },
                ("badge", Value::Boolean(on)) => StockChange::Badge(on),
                ("enabled", Value::Boolean(on)) => StockChange::Enabled(on),
                _ => return Ok((false, Some(crate::world::phone::INVALID))),
            };
            Ok(done(c.registry().stock(player, &c.resource, &word, change)))
        },
    )?;
    context.add(
        lua,
        table,
        "stockMode",
        |_, (player, word): (u64, String), c| {
            let defaults = defaults(c.world.as_ref());
            Ok(c.registry()
                .stock_mode(player, &word, &defaults)
                .map(Mode::word))
        },
    )?;
    context.add(
        lua,
        table,
        "stockEnabled",
        |_, (player, word): (u64, String), c| Ok(c.registry().stock_enabled(player, &word)),
    )?;
    Ok(())
}

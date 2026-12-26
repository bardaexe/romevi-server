// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Game movies shown from in-game functions (`ingame/gfx.lua`): the movies of this game, all
//! resources together, their bounds, and the primitives that make, place, show, drive and delete
//! them. Each call goes straight to the framework through the game ([`Game::gfx`], on the frame
//! the run is resumed in, which is the frame that advances the movies), so `Get` and `Call`
//! answer at once.

use super::*;
use romevi_session::gfx::{calls, limits};
use serde_json::json;

/// The movies the in-game functions of this game have now.
pub(super) struct Gfxs {
    game: Option<Arc<dyn Game>>,
    /// The last number given; a movie's number is never given again in this game.
    last: u32,
    live: BTreeMap<u32, Made>,
}

/// One movie: whose it is and the run that made it.
struct Made {
    resource: String,
    task: u64,
}

impl Gfxs {
    pub(super) fn new(game: Option<Arc<dyn Game>>) -> Self {
        Self {
            game,
            last: 0,
            live: BTreeMap::new(),
        }
    }

    /// A number for a new movie of `resource`'s run `task`, or why it cannot have one.
    fn number(&mut self, resource: &str, task: u64) -> Result<u32, String> {
        let of_run = self
            .live
            .values()
            .filter(|made| made.resource == resource && made.task == task)
            .count();
        if of_run >= limits::PER_RUN {
            return Err(format!(
                "a run shows at most {} game movies at once",
                limits::PER_RUN
            ));
        }
        if self.live.len() >= limits::PER_GAME {
            return Err(format!(
                "the in-game functions of a game show at most {} game movies at once",
                limits::PER_GAME
            ));
        }
        let id = self
            .last
            .checked_add(1)
            .ok_or("no movie numbers are left in this game")?;
        self.last = id;
        self.live.insert(
            id,
            Made {
                resource: resource.to_owned(),
                task,
            },
        );
        Ok(id)
    }

    /// Whether movie `id` is `resource`'s.
    fn owned(&self, resource: &str, id: u32) -> bool {
        self.live
            .get(&id)
            .is_some_and(|made| made.resource == resource)
    }

    /// Call `which` of the game for `resource`.
    fn call(
        &self,
        resource: &str,
        which: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        match &self.game {
            Some(game) => game.gfx(resource, which, args),
            None => Err("game movies are not shown here".to_owned()),
        }
    }

    /// Delete `resource`'s movie `id`; whether it was there.
    fn delete(&mut self, resource: &str, id: u32) -> bool {
        if !self.owned(resource, id) {
            return false;
        }
        self.live.remove(&id);
        // Gone here whatever the game says: a movie the game lost is gone too.
        let _ = self.call(resource, calls::DELETE, vec![json!(id)]);
        true
    }

    /// Run `task` of `resource` ended (or every run of it, with `None`): its movies go.
    pub(super) fn end(&mut self, resource: &str, task: Option<u64>) -> Vec<u32> {
        let gone: Vec<u32> = self
            .live
            .iter()
            .filter(|(_, made)| made.resource == resource && task.is_none_or(|t| made.task == t))
            .map(|(id, _)| *id)
            .collect();
        for id in &gone {
            self.delete(resource, *id);
        }
        gone
    }
}

/// The error a primitive raises: `where` and why.
fn failure(place: &str, why: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(format!("{place}: {why}"))
}

/// The numbers `gfxCreate` and `gfxPlace` take: x, y, width, height, order.
type PlaceNumbers = (f64, f64, f64, f64, i64);

fn place_args(id: u32, numbers: PlaceNumbers) -> (calls::Place, Vec<serde_json::Value>) {
    let (x, y, width, height, order) = numbers;
    let place = calls::Place {
        rect: [x, y, width, height],
        order,
    };
    (
        place,
        vec![
            json!(id),
            json!(x),
            json!(y),
            json!(width),
            json!(height),
            json!(order),
        ],
    )
}

/// `gfxCreate`, `gfxPlace`, `gfxShow`, `gfxSet`, `gfxGet`, `gfxCall` and `gfxDelete` for
/// resource `name`.
pub(super) fn install_gfx(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    gfxs: &Arc<Mutex<Gfxs>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxCreate",
        lua.create_function(move |_, (file, numbers): (String, PlaceNumbers)| {
            let place = "Gfx.Create";
            let task = locked(&out)?
                .current
                .ok_or_else(|| failure(place, "it works inside an in-game function's run"))?;
            romevi_session::gfx::check_name(&file).map_err(|why| failure(place, why))?;
            let mut gfxs = locked(&registry)?;
            let id = gfxs
                .number(&owner, task)
                .map_err(|why| failure(place, why))?;
            let (at, mut args) = place_args(id, numbers);
            if let Some(why) = at.problem() {
                gfxs.live.remove(&id);
                return Err(failure(place, why));
            }
            args.insert(1, json!(file));
            match gfxs.call(&owner, calls::CREATE, args) {
                Ok(answer) if answer.first() == Some(&json!(false)) => {
                    gfxs.live.remove(&id);
                    Ok(None)
                }
                Ok(_) => Ok(Some(id)),
                Err(why) => {
                    gfxs.live.remove(&id);
                    Err(failure(place, why))
                }
            }
        })?,
    )?;
    install_place_and_show(lua, primitives, gfxs, name)?;
    install_values(lua, primitives, gfxs, name)
}

fn install_place_and_show(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    gfxs: &Arc<Mutex<Gfxs>>,
    name: &str,
) -> mlua::Result<()> {
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxPlace",
        lua.create_function(move |_, (id, numbers): (u32, PlaceNumbers)| {
            let place = "gfx:Place";
            let gfxs = owned(&registry, &owner, id, place)?;
            let (at, args) = place_args(id, numbers);
            if let Some(why) = at.problem() {
                return Err(failure(place, why));
            }
            gfxs.call(&owner, calls::PLACE, args)
                .map(|_| ())
                .map_err(|why| failure(place, why))
        })?,
    )?;
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxShow",
        lua.create_function(move |_, (id, shown): (u32, bool)| {
            let gfxs = owned(&registry, &owner, id, "gfx:Show")?;
            gfxs.call(&owner, calls::SHOW, vec![json!(id), json!(shown)])
                .map(|_| ())
                .map_err(|why| failure("gfx:Show", why))
        })?,
    )?;
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxDelete",
        lua.create_function(move |_, id: u32| Ok(locked(&registry)?.delete(&owner, id)))?,
    )
}

/// The registry, locked, when movie `id` is `owner`'s.
fn owned<'a>(
    registry: &'a Mutex<Gfxs>,
    owner: &str,
    id: u32,
    place: &str,
) -> mlua::Result<std::sync::MutexGuard<'a, Gfxs>> {
    let gfxs = locked(registry)?;
    if !gfxs.owned(owner, id) {
        return Err(failure(place, "this movie was deleted"));
    }
    Ok(gfxs)
}

/// A value from Lua for a movie, checked.
fn value_of(lua: &mlua::Lua, value: Value, place: &str) -> mlua::Result<serde_json::Value> {
    let value: serde_json::Value = crate::from_lua(lua, value)?;
    match calls::value_problem(&value) {
        Some(why) => Err(failure(place, why)),
        None => Ok(value),
    }
}

/// A path under a movie's root, checked.
fn path_of(path: &str, place: &str) -> mlua::Result<serde_json::Value> {
    match calls::path_problem(path) {
        Some(why) => Err(failure(place, why)),
        None => Ok(json!(path)),
    }
}

/// The first answer, as Lua.
fn answer(lua: &mlua::Lua, results: &[serde_json::Value]) -> mlua::Result<Value> {
    match results.first() {
        Some(first) => crate::to_lua(lua, first),
        None => Ok(Value::Nil),
    }
}

fn install_values(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    gfxs: &Arc<Mutex<Gfxs>>,
    name: &str,
) -> mlua::Result<()> {
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxSet",
        lua.create_function(move |lua, (id, path, value): (u32, String, Value)| {
            let place = "gfx:Set";
            let gfxs = owned(&registry, &owner, id, place)?;
            let args = vec![
                json!(id),
                path_of(&path, place)?,
                value_of(lua, value, place)?,
            ];
            gfxs.call(&owner, calls::SET, args)
                .map(|_| ())
                .map_err(|why| failure(place, why))
        })?,
    )?;
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxGet",
        lua.create_function(move |lua, (id, path): (u32, String)| {
            let place = "gfx:Get";
            let gfxs = owned(&registry, &owner, id, place)?;
            let results = gfxs
                .call(&owner, calls::GET, vec![json!(id), path_of(&path, place)?])
                .map_err(|why| failure(place, why))?;
            answer(lua, &results)
        })?,
    )?;
    let (registry, owner) = (Arc::clone(gfxs), name.to_owned());
    primitives.set(
        "gfxCall",
        lua.create_function(move |lua, (id, path, rest): (u32, String, MultiValue)| {
            let place = "gfx:Call";
            if rest.len() > calls::MAX_ARGUMENTS {
                return Err(failure(
                    place,
                    format!("a call passes at most {} arguments", calls::MAX_ARGUMENTS),
                ));
            }
            let gfxs = owned(&registry, &owner, id, place)?;
            let mut args = vec![json!(id), path_of(&path, place)?];
            for value in rest {
                args.push(value_of(lua, value, place)?);
            }
            let results = gfxs
                .call(&owner, calls::CALL, args)
                .map_err(|why| failure(place, why))?;
            answer(lua, &results)
        })?,
    )
}

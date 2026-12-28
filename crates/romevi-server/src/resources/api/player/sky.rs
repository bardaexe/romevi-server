// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `LoadingScreen` and `SkyCamera`: the rules are `crate::world::sky`, kept in the
//! `Book` so a script's call counts at once. A call that a promise waits for gives its
//! token; the game's word settles it through the internal hook [`SKY_TOLD`], which the host fires
//! (`resources::host`).
//!
//! - `P.screenShow(id, text?, seconds)`, `P.screenHide(id)`, `P.skyRise(id, over, seconds)`,
//!   `P.skyMove(id, over)`, `P.skyLand(id, {x, y, z}?, seconds)`: the token, or nothing and why not.
//! - `P.screenText(id, text?)`, `P.screenRelease(id)`, `P.skyRelease(id)`: `true`, or `false` and why.
//! - `P.skyTold(id)`: whether the loading screen shows and the camera's stage; nothing before the game
//!   said. `P.skySupport(id)`: whether the game knows this, and whether it holds a camera; nothing before
//!   it answered.
//!
//! `over` is `{ at = {x, y, z}?, height = ?, angle = ?, heading = ?, seconds = ? }`.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use romevi_script::mlua;
use romevi_session::PlayerId;
use romevi_session::sky::Over;

use super::{Players, book, player_id};
use crate::app::Hub;
use crate::world::sky::{HOLD, HOLDS, Refused, Skies};

/// To server resources: a promise of `LoadingScreen` or `SkyCamera` ended. Its arguments: the token,
/// and why it did not come about, or nothing.
pub(in crate::resources) const SKY_TOLD: &str = "romevi:skyTold";
/// The word of a player who watches from a resource's camera (`player:Spectate`).
const SPECTATING: &str = "spectating";
const MS_IN_SECOND: f32 = 1000.0;

/// How the camera stands until a script says otherwise.
const FIRST: Over = Over {
    at: None,
    height: 400.0,
    angle: 90.0,
    heading: 0.0,
    ms: 3000,
};

/// What a script is given: a promise's token, or why there is none.
type Token = (Option<u32>, Option<&'static str>);

fn token(made: Result<u32, Refused>) -> Token {
    match made {
        Ok(token) => (Some(token), None),
        Err(refused) => (None, Some(refused.word())),
    }
}

fn answer(made: Result<(), Refused>) -> (bool, Option<&'static str>) {
    match made {
        Ok(()) => (true, None),
        Err(refused) => (false, Some(refused.word())),
    }
}

/// The end of a hold of `seconds` from `now`.
fn until(seconds: Option<f64>, now: Instant) -> Instant {
    let hold = seconds
        .filter(|seconds| seconds.is_finite())
        .map_or(HOLD, |seconds| {
            Duration::from_secs_f64(seconds.clamp(*HOLDS.start(), *HOLDS.end()))
        });
    now + hold
}

/// A script's seconds as the wire's milliseconds (a number out of its bounds is bounded there).
fn milliseconds(seconds: f32) -> u32 {
    (seconds * MS_IN_SECOND) as u32
}

fn place(table: &mlua::Table) -> mlua::Result<[f32; 3]> {
    Ok([table.get(1)?, table.get(2)?, table.get(3)?])
}

/// What a script's table says of how the camera stands; what it leaves out stays as it was.
struct Change {
    at: Option<[f32; 3]>,
    height: Option<f32>,
    angle: Option<f32>,
    heading: Option<f32>,
    seconds: Option<f32>,
}

impl Change {
    fn of(table: &mlua::Table) -> mlua::Result<Self> {
        let at = table.get::<Option<mlua::Table>>("at")?;
        Ok(Self {
            at: at.map(|at| place(&at)).transpose()?,
            height: table.get("height")?,
            angle: table.get("angle")?,
            heading: table.get("heading")?,
            seconds: table.get("seconds")?,
        })
    }

    fn on(&self, from: Over) -> Over {
        Over {
            at: self.at.or(from.at),
            height: self.height.unwrap_or(from.height),
            angle: self.angle.unwrap_or(from.angle),
            heading: self.heading.unwrap_or(from.heading),
            ms: self.seconds.map_or(from.ms, milliseconds),
        }
    }
}

/// Work on the loading screens and cameras the scripts and the host share.
pub(in crate::resources) fn with_skies<R>(
    players: &Players,
    work: impl FnOnce(&mut Skies) -> R,
) -> R {
    work(&mut book(players).skies)
}

/// Work on them that needs to know who is in the world.
pub(in crate::resources) fn with_skies_and_spawned(
    players: &Players,
    work: impl FnOnce(&mut Skies, &dyn Fn(u64) -> bool),
) {
    let mut book = book(players);
    let book = &mut *book;
    let spawned = &book.spawned;
    work(&mut book.skies, &|id| spawned.contains(&id));
}

/// Add the primitives of this file to `primitives`, for resource `name`.
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    screen(name, lua, primitives, players)?;
    going_up(name, lua, primitives, players, world)?;
    coming_down(name, lua, primitives, players)?;
    let book_of = Arc::clone(players);
    primitives.set(
        "skyTold",
        lua.create_function(move |_, id: i64| {
            let told = with_skies(&book_of, |skies| skies.told(player_id(id)));
            Ok(told.map_or((None, None), |told| {
                (Some(told.screen), Some(told.camera.word()))
            }))
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "skySupport",
        lua.create_function(move |_, id: i64| {
            let support = with_skies(&book_of, |skies| skies.support(player_id(id)));
            Ok(support.map_or((None, None), |(known, camera)| (Some(known), Some(camera))))
        })?,
    )
}

/// The primitives of `LoadingScreen`.
fn screen(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "screenShow",
        lua.create_function(
            move |_, (id, text, seconds): (i64, Option<String>, Option<f64>)| {
                let until = until(seconds, Instant::now());
                Ok(token(with_skies(&book_of, |skies| {
                    skies.show((player_id(id), &owner), text, until)
                })))
            },
        )?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "screenHide",
        lua.create_function(move |_, id: i64| {
            let until = Instant::now() + HOLD;
            Ok(token(with_skies(&book_of, |skies| {
                skies.hide(player_id(id), &owner, until)
            })))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "screenText",
        lua.create_function(move |_, (id, text): (i64, Option<String>)| {
            Ok(answer(with_skies(&book_of, |skies| {
                skies.set_text(player_id(id), &owner, text)
            })))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "screenRelease",
        lua.create_function(move |_, id: i64| {
            Ok(answer(with_skies(&book_of, |skies| {
                skies.release_screen(player_id(id), &owner)
            })))
        })?,
    )
}

/// The primitives of `SkyCamera` that hold it above.
fn going_up(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let (book_of, owner, hub) = (Arc::clone(players), name.to_owned(), world.cloned());
    primitives.set(
        "skyRise",
        lua.create_function(
            move |_, (id, table, seconds): (i64, mlua::Table, Option<f64>)| {
                let over = Change::of(&table)?.on(FIRST);
                let id = player_id(id);
                let shared = hub.as_ref().and_then(Weak::upgrade);
                if shared.is_some_and(|hub| hub.world(|world| world.watches(PlayerId::new(id)))) {
                    return Ok((None, Some(SPECTATING)));
                }
                let until = until(seconds, Instant::now());
                Ok(token(with_skies(&book_of, |skies| {
                    skies.rise((id, &owner), over, until)
                })))
            },
        )?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "skyMove",
        lua.create_function(move |_, (id, table): (i64, mlua::Table)| {
            let change = Change::of(&table)?;
            Ok(token(with_skies(&book_of, |skies| {
                skies.move_to((player_id(id), &owner), |from| change.on(from))
            })))
        })?,
    )
}

/// The primitives of `SkyCamera` that let it down.
fn coming_down(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "skyLand",
        lua.create_function(
            move |_, (id, at, seconds): (i64, Option<mlua::Table>, Option<f32>)| {
                let at = at.map(|at| place(&at)).transpose()?;
                let ms = seconds.map_or(crate::world::sky::DOWN_MS, milliseconds);
                let id = player_id(id);
                let mut book = book(&book_of);
                let spawned = book.spawned.contains(&id);
                let landing = book
                    .skies
                    .land((id, &owner), (at, ms), (spawned, Instant::now()));
                Ok(token(landing))
            },
        )?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "skyRelease",
        lua.create_function(move |_, id: i64| {
            let id = player_id(id);
            let mut book = book(&book_of);
            let spawned = book.spawned.contains(&id);
            let released = book
                .skies
                .release_camera(id, &owner, (spawned, Instant::now()));
            Ok(answer(released))
        })?,
    )
}

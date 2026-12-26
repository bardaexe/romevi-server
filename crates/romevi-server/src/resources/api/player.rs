// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side of the scripting API's `Player` and the hooks of `Fight`, `World` and
//! `Streets` (docs/design/SCRIPT-API.md, 3.1 and 3.10 to 3.12; their Lua is `romevi-script`'s
//! `api/player.lua`, `fight.lua`, `world.lua` and `streets.lua`; `Server`'s and `Streets`'
//! primitives are `api/server.rs` and `api/streets.rs`).
//!
//! - **What the server keeps of a player for scripts** ([`Book`]): whether they are spawned
//!   (their game confirmed a spawn, until they are despawned, spawned again or their game
//!   reconnects), their team, and the weapon resources gave them. The weapon is ordered to the
//!   player's game at once (`Order::GiveWeapon`) and again after each spawn it confirms, so a
//!   game that reconnected or respawned has it; it stays until a resource takes it. Who left is
//!   kept a while by name and account (`departed.rs`): a late hit or death still names them.
//! - **Health and armour** are the world's, as the fight referee keeps them
//!   (`crate::world::fights::Standing`): `setPlayerHealth`, `playerArmour` and
//!   `setPlayerArmour` ask the world ([`set_health`], [`set_armour`]). The world orders the
//!   armour to the player's game (`Order::Armour`), and again after each spawn it confirms
//!   (`Host::entered`); damage lowers it and a death takes it.
//! - **The primitives** the class files build on, added to each resource's `P` ([`install`]).
//! - **The hooks** ([`fire`], [`street`]): what the server tells resources as the old events is
//!   also fired as the new hooks, `Player.OnDied`, `World.OnExplosion` and the rest;
//!   `Player.OnDamaged` is asked before the damage is dealt ([`damage_asked`]).
use crate::world::blasts::orders::{EXPLOSION, FIRE, PROJECTILE};
use crate::world::carries::{CARRY_ENDED, CARRY_STARTED};
use crate::world::fights::orders::PLAYER_DIED;
use crate::world::objects::map::MAP_OBJECT_CHANGED;
use romevi_script::{Runtime, ScriptPlayer, mlua};
use romevi_session::order::Order;
use romevi_session::resource::Event;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, Weak},
    time::Instant,
};

/// `setPlayerHealth` carried out: whether the health was set, or why not (`gone`, `dead`).
fn set_health(shared: &crate::app::Hub, player: u64, health: f32) -> (bool, Option<&'static str>) {
    let player = romevi_session::PlayerId::new(player);
    let made = shared.decide(|world| world.set_player_health(player, health, Instant::now()));
    refused_as(made)
}

/// `setPlayerArmour` carried out: whether the armour was set, or why not (`gone`, `dead`).
fn set_armour(shared: &crate::app::Hub, player: u64, armour: f32) -> (bool, Option<&'static str>) {
    let player = romevi_session::PlayerId::new(player);
    refused_as(shared.decide(|world| world.set_player_armour(player, armour)))
}

/// A world's answer to a resource's health or armour, as the script hears it.
fn refused_as(made: Result<(), &'static str>) -> (bool, Option<&'static str>) {
    match made {
        Ok(()) => (true, None),
        Err("no such player") => (false, Some("gone")),
        Err(_) => (false, Some("dead")),
    }
}

mod aim;
#[cfg(test)]
mod aim_tests;
pub(in crate::resources) mod ammo;
mod animation;
#[cfg(test)]
mod animation_tests;
#[cfg(test)]
mod arrival_tests;
mod attachments;
#[cfg(test)]
mod attachments_tests;
pub(in crate::resources) mod attributes;
mod carry;
#[cfg(test)]
mod carry_tests;
mod collision;
#[cfg(test)]
mod collision_tests;
mod condition;
#[cfg(test)]
mod condition_tests;
pub(in crate::resources) mod data;
#[cfg(test)]
mod data_lua_tests;
mod departed;
#[cfg(test)]
mod departed_tests;
mod fastening;
#[cfg(test)]
mod fastening_tests;
#[cfg(test)]
mod health_tests;
pub(in crate::resources) mod look;
pub(in crate::resources) use attachments::attachments_of;
pub(in crate::resources) use look::{LOOK_MADE, with_looks};
mod holds;
#[cfg(test)]
mod holds_tests;
mod interiors;
#[cfg(test)]
mod interiors_tests;
#[cfg(test)]
mod look_tests;
mod map_bounds;
#[cfg(test)]
mod map_bounds_tests;
mod map_parts;
#[cfg(test)]
mod map_parts_tests;
mod money;
mod motion;
mod scenery;
#[cfg(test)]
mod scenery_tests;
pub(in crate::resources) mod screens;
pub(in crate::resources) use money::{money_asked, money_changed};
#[cfg(test)]
mod combat_tests;
#[cfg(test)]
mod money_tests;
#[cfg(test)]
mod seat_tests;
#[cfg(test)]
mod server_tests;
mod spectate;
#[cfg(test)]
mod spectate_tests;
#[cfg(test)]
mod start_tests;
mod systems;
#[cfg(test)]
mod systems_tests;
#[cfg(test)]
mod tests;
mod unlocks;
#[cfg(test)]
mod unlocks_tests;

/// The most orders kept for the host to queue: a game that stopped taking them loses the oldest.
const MAX_KEPT_ORDERS: usize = 1024;
/// A player's weapon and its attachments, as resources gave them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Kit {
    weapon: Option<u32>,
    /// The attachments on the weapon (`attachments.rs`); empty without a weapon.
    attachments: Vec<u32>,
}

/// What the server keeps of the players for the scripting API.
#[derive(Debug, Default)]
pub(in crate::resources) struct Book {
    spawned: BTreeSet<u64>,
    /// Each player's team, and the resource that set it (its teams go when it stops).
    teams: BTreeMap<u64, (String, String)>,
    kits: BTreeMap<u64, Kit>,
    /// The animation each player plays, as a resource asked (`animation`).
    animations: BTreeMap<u64, animation::Playing>,
    /// The interiors' entity sets resources changed, by place (whole centimetres) and set.
    interiors: BTreeMap<([i32; 3], u32), interiors::Changed>,
    /// The map parts of the game's own world resources show or hide, and who holds each.
    map_parts: holds::Holds<u64, bool>,
    /// The box each resource's map fills (`map_bounds`), by resource.
    map_bounds: BTreeMap<String, romevi_session::order::MapBox>,
    /// The game's own scenery objects resources hide, and who hides each.
    scenery: holds::Holds<scenery::Scenery, ()>,
    /// Orders to players' games, until the host queues them.
    orders: Vec<(u64, Order)>,
    /// Players a removal (kick, ban) was ordered for: they leave as `'kicked'`.
    kicked: BTreeSet<u64>,
    /// The players' shared data (`player:SetData`).
    data: crate::resources::data_shelf::Shelf<u64>,
    /// Players whose game said it is ending itself (`game.ended`): they leave as `'crashed'`.
    ended: BTreeSet<u64>,
    /// Who each player is drawn as, the look orders waiting for answers and the spawn holds.
    looks: crate::world::looks::Looks,
    /// Which players resources made pass through each other.
    collisions: crate::world::collisions::Collisions,
    /// The players who left a short while ago, so a death reported after they left names them.
    departed: departed::Departed,
    /// The character attribute ranks resources set (`attributes`).
    attributes: attributes::Ranks,
    screens: crate::world::screens::Screens,
}

pub(in crate::resources) type Players = Arc<Mutex<Book>>;

fn book(players: &Players) -> std::sync::MutexGuard<'_, Book> {
    players.lock().unwrap_or_else(|e| e.into_inner())
}

impl Book {
    fn order(&mut self, player: u64, order: Order) {
        // A game that stopped taking orders loses the oldest, never the server its memory.
        if self.orders.len() >= MAX_KEPT_ORDERS {
            self.orders.remove(0);
        }
        self.orders.push((player, order));
    }

    /// Resource `name` is gone: the map parts and scenery objects it held go back, and its
    /// map's box goes.
    fn give_back_world_of(&mut self, name: &str) {
        self.stop_map_parts_of(name);
        self.stop_map_bounds_of(name);
        self.stop_scenery_of(name);
    }
}

/// Player `id` is gone: the server forgets what it kept, and says why they went, as
/// `Player.OnLeft` gives it. A removal the server ordered counts before the game's own end.
pub(in crate::resources) fn left(players: &Players, id: u64) -> &'static str {
    let mut book = book(players);
    book.stop_animation(id);
    book.spawned.remove(&id);
    book.teams.remove(&id);
    book.attachments_left(id);
    book.kits.remove(&id);
    book.orders.retain(|(player, _)| *player != id);
    book.data.left(id);
    book.attributes.left(id);
    book.collisions.left(id);
    book.tell_collisions();
    let ended = book.ended.remove(&id);
    if book.kicked.remove(&id) {
        "kicked"
    } else if ended {
        "crashed"
    } else {
        "disconnected"
    }
}

/// `player` left at `now`: kept a while, so a death reported after they left still names them.
pub(in crate::resources) fn departed(players: &Players, player: &ScriptPlayer, now: Instant) {
    book(players).departed.left(player, now);
}

/// Whether player `id`'s game confirmed a spawn (and they were not taken out since).
pub(in crate::resources) fn is_spawned(players: &Players, id: u64) -> bool {
    book(players).spawned.contains(&id)
}

/// Player `id`'s game reconnected: they are not in the world until spawned again, and an end
/// their old game announced no longer holds.
pub(in crate::resources) fn reconnected(players: &Players, id: u64) {
    let mut book = book(players);
    book.spawned.remove(&id);
    book.ended.remove(&id);
}

/// Player `id` is out of the world until a spawn is confirmed (despawned, or spawned again).
pub(in crate::resources) fn despawned(players: &Players, id: u64) {
    book(players).spawned.remove(&id);
}

/// Player `id`'s game confirmed a spawn: they are in the world, and their game is given their
/// weapon and attribute ranks again (their armour is the world's: `Host::entered`).
pub(in crate::resources) fn spawned(players: &Players, id: u64) {
    let mut book = book(players);
    book.stop_animation(id);
    book.spawned.insert(id);
    book.kit_orders(id);
    book.attribute_orders(id);
    book.show_attachments(id);
    book.show_animations(id);
    book.show_interiors(id);
    book.show_map_parts(id);
    book.show_map_bounds(id);
    book.show_scenery_hides(id);
    book.show_collisions(id);
}

/// A removal was ordered for player `id`.
pub(in crate::resources) fn kicked(players: &Players, id: u64) {
    book(players).kicked.insert(id);
}

/// Player `id`'s game said it is ending itself.
pub(in crate::resources) fn ended(players: &Players, id: u64) {
    book(players).ended.insert(id);
}

/// A fight rule passed on to the referee: a team is kept here too, for `player:GetTeam`.
pub(in crate::resources) fn rule(
    players: &Players,
    resource: &str,
    rule: &romevi_script::FightRule,
) {
    if let romevi_script::FightRule::Team { player, team } = rule {
        let teams = &mut book(players).teams;
        match team {
            Some(team) => teams.insert(*player, (team.clone(), resource.to_owned())),
            None => teams.remove(player),
        };
    }
}

/// Resource `name` stopped: the teams it set go, as the referee's do, the animations it
/// started stop, and the players it made pass through others collide again.
pub(in crate::resources) fn stopped(players: &Players, name: &str) {
    {
        let mut book = book(players);
        book.teams.retain(|_, (_, resource)| resource != name);
        book.stop_animations_of(name);
        book.stop_interiors_of(name);
        book.give_back_world_of(name);
        book.collisions.stopped(name);
        book.tell_collisions();
    }
    look::stopped(players, name);
}

/// The orders to players' games waiting to be queued.
pub(in crate::resources) fn orders(players: &Players) -> Vec<(u64, Order)> {
    std::mem::take(&mut book(players).orders)
}

/// Add the primitives of `Player`, `Arrival`, `Server`, `Assets`, `Textures`, `World`,
/// `Streets` and `Voice` to every server resource of `runtime`.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    players: Players,
    world: Option<Weak<crate::app::Hub>>,
) {
    runtime.also_configure(move |name, lua| {
        primitives(name, lua, &players, world.as_ref())?;
        super::server::primitives(lua, world.as_ref())?;
        super::voice::primitives(lua, world.as_ref())?;
        super::assets::primitives(lua, world.as_ref())?;
        super::textures::primitives(name, lua, world.as_ref())?;
        super::occluder::primitives(name, lua, world.as_ref())?;
        super::fight::primitives(name, lua, world.as_ref())?;
        super::anticheat::primitives(name, lua, world.as_ref())?;
        super::world::primitives(name, lua, world.as_ref())?;
        super::streets::primitives(name, lua, world.as_ref())?;
        super::vehicle::proposals::primitives(name, lua, world.as_ref())?;
        super::arrival::primitives(name, lua, world.as_ref())
    });
}

/// A player id from a script's number; 0 (no player) when it is not one.
fn player_id(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn primitives(
    name: &str,
    lua: &mlua::Lua,
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    team_primitives(name, lua, &primitives, players)?;
    kit_primitives(lua, &primitives, players)?;
    armour_primitives(lua, &primitives, world)?;
    attachments::primitives(lua, &primitives, players)?;
    animation::primitives(name, lua, &primitives, players)?;
    interiors::primitives(name, lua, &primitives, players)?;
    map_parts::primitives(name, lua, &primitives, players)?;
    map_bounds::primitives(name, lua, &primitives, players)?;
    scenery::primitives(name, lua, &primitives, players)?;
    collision::primitives(name, lua, &primitives, players)?;
    departed::primitives(lua, &primitives, players)?;
    screens::primitives(lua, &primitives, players)?;
    let world = world.cloned();
    seats(lua, &primitives, world.as_ref())?;
    round_trip(lua, &primitives, world.as_ref())?;
    motion::primitives(lua, &primitives, world.as_ref())?;
    carry::primitives(name, lua, &primitives, world.as_ref())?;
    condition::primitives(lua, &primitives, world.as_ref())?;
    fastening::primitives(lua, &primitives, world.as_ref())?;
    aim::primitives(lua, &primitives, world.as_ref())?;
    money::money(lua, &primitives, world.as_ref())?;
    data::primitives(name, lua, &primitives, players, world.as_ref())?;
    attributes::primitives(lua, &primitives, players, world.as_ref())?;
    ammo::primitives(lua, &primitives, world.as_ref())?;
    systems::systems(name, lua, &primitives, world.as_ref())?;
    unlocks::unlocks(name, lua, &primitives, world.as_ref())?;
    spectate::primitives(name, lua, &primitives, world.as_ref())?;
    look::looks(name, lua, &primitives, players)?;
    let server = world.clone();
    primitives.set(
        "setPlayerHealth",
        lua.create_function(move |_, (player, health): (i64, f32)| {
            let Some(shared) = server.as_ref().and_then(Weak::upgrade) else {
                return Ok((false, Some("gone")));
            };
            Ok(set_health(&shared, player_id(player), health))
        })?,
    )?;
    Ok(())
}

/// Whether a player is in the world, and their team.
fn team_primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "playerSpawned",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of).spawned.contains(&player_id(player)))
        })?,
    )?;
    // A spawn or a despawn ordered: not in the world until their game confirms (at once, not
    // only once the order went out).
    let book_of = Arc::clone(players);
    primitives.set(
        "playerOut",
        lua.create_function(move |_, player: i64| {
            book(&book_of).spawned.remove(&player_id(player));
            Ok(())
        })?,
    )?;
    let book_of = Arc::clone(players);
    primitives.set(
        "playerTeam",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of)
                .teams
                .get(&player_id(player))
                .map(|(team, _)| team.clone()))
        })?,
    )?;
    let (book_of, owner) = (Arc::clone(players), name.to_owned());
    primitives.set(
        "setPlayerTeam",
        lua.create_function(move |_, (player, team): (i64, Option<String>)| {
            rule(
                &book_of,
                &owner,
                &romevi_script::FightRule::Team {
                    player: player_id(player),
                    team,
                },
            );
            Ok(())
        })?,
    )?;
    Ok(())
}

/// The weapon the server gave a player (the weapon's other primitives are `attachments.rs`).
fn kit_primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    players: &Players,
) -> mlua::Result<()> {
    let book_of = Arc::clone(players);
    primitives.set(
        "playerKit",
        lua.create_function(move |_, player: i64| {
            Ok(book(&book_of)
                .kits
                .get(&player_id(player))
                .and_then(|kit| kit.weapon))
        })?,
    )?;
    Ok(())
}

/// A player's armour, as the world keeps it: read (nil for a player the world does not have),
/// and set.
fn armour_primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let hub = world.cloned();
    primitives.set(
        "playerArmour",
        lua.create_function(move |_, player: i64| {
            let player = romevi_session::PlayerId::new(player_id(player));
            let shared = hub.as_ref().and_then(Weak::upgrade);
            Ok(shared.and_then(|shared| shared.world(|world| world.player_armour(player))))
        })?,
    )?;
    let hub = world.cloned();
    primitives.set(
        "setPlayerArmour",
        lua.create_function(move |_, (player, armour): (i64, f32)| {
            let Some(shared) = hub.as_ref().and_then(Weak::upgrade) else {
                return Ok((false, Some("gone")));
            };
            Ok(set_armour(&shared, player_id(player), armour))
        })?,
    )?;
    Ok(())
}

/// `playerPing(id)`, for `player:GetPing`: the round trip to the player's game in whole
/// milliseconds, as their connection estimates it, or nil when no connection holds their seat.
fn round_trip(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let hub = world.clone();
    primitives.set(
        "playerPing",
        lua.create_function(move |_, id: i64| {
            let player = Some(player_id(id))
                .filter(|id| *id != 0)
                .map(romevi_session::PlayerId::new);
            let round_trip = player
                .zip(hub.upgrade())
                .and_then(|(player, shared)| shared.player_round_trip(player));
            Ok(round_trip.map(|took| u64::try_from(took.as_millis()).unwrap_or(u64::MAX)))
        })?,
    )?;
    Ok(())
}

fn seats(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    use romevi_session::PlayerId;
    let Some(world) = world else {
        return Ok(());
    };
    let player = |value: i64| {
        u64::try_from(value)
            .ok()
            .filter(|id| *id != 0)
            .map(PlayerId::new)
    };
    let hub = world.clone();
    primitives.set(
        "playerSeat",
        lua.create_function(move |_, id: i64| {
            let seat = player(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.vehicle_of(id));
            Ok((
                seat.map(|(vehicle, _)| u64::from(vehicle.get())),
                seat.map(|(_, seat)| seat),
            ))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "putPlayerIn",
        lua.create_function(move |_, (id, vehicle, seat): (i64, i64, i8)| {
            let gone = (false, Some("gone"));
            let (Some(id), Some(vehicle), Some(shared)) = (
                player(id),
                u64::try_from(vehicle).ok().and_then(super::entity::entity),
                hub.upgrade(),
            ) else {
                return Ok(gone);
            };
            let (now, requires_spawn) = (std::time::Instant::now(), shared.requires_spawn());
            Ok(super::entity::answer(shared.decide(|world| {
                let seated = world.put_in_vehicle(id, (vehicle, seat), now, requires_spawn)?;
                // Fastened, they are let go first: their game leaves the target, then sits.
                let ended = crate::world::fastenings::Ended::Moved;
                let mut decisions = world.detach_player(id, ended, now).unwrap_or_default();
                decisions.extend(seated);
                Ok(decisions)
            })))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "takePlayerOut",
        lua.create_function(move |_, (id, jump): (i64, bool)| {
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(false);
            };
            Ok(shared.vehicle_of(id).is_some_and(|(vehicle, _)| {
                shared
                    .decide(|world| world.take_out_of_vehicle(id, vehicle, jump).ok_or(()))
                    .is_ok()
            }))
        })?,
    )?;
    Ok(())
}

/// Fire `id` with `args` when a resource has a handler for it; whether it was allowed.
fn hook(runtime: &mut Runtime, id: &str, args: &[Value]) -> bool {
    !runtime.listens_to(id) || runtime.fire(id, args)
}

/// What the server told the resources as event `event` about `source`, also as the new hooks.
pub(in crate::resources) fn fire(
    runtime: &mut Runtime,
    players: &Players,
    event: &Event,
    source: u64,
) {
    let first = event.args.first().cloned().unwrap_or(Value::Null);
    match event.name.as_str() {
        crate::resources::entry::PLAYER_SPAWNED => {
            hook(runtime, "Player.OnSpawned", &[json!(source)]);
        }
        PLAYER_DIED => {
            book(players).stop_animation(source);
            hook(runtime, "Player.OnDied", &[json!(source), first]);
        }
        CARRY_STARTED | CARRY_ENDED => carry::fire(runtime, event),
        crate::world::fastenings::PLAYER_DETACHED => {
            hook(runtime, "Player.OnDetached", &event.args);
        }
        aim::PLAYER_SHOT | aim::PLAYER_AIMING_AT => aim::fire(runtime, event, source),
        crate::world::ammo::AMMO_CHANGED => ammo::changed(runtime, event, source),
        EXPLOSION => {
            hook(runtime, "World.OnExplosion", &[first, json!(source)]);
        }
        PROJECTILE => {
            hook(runtime, "World.OnProjectile", &[json!(source), first]);
        }
        FIRE => {
            hook(runtime, "World.OnFire", &[first, json!(source)]);
        }
        MAP_OBJECT_CHANGED => {
            hook(runtime, "World.OnMapObjectChanged", &[first, json!(source)]);
        }
        _ => {}
    }
}

/// `Player.OnDamaged` for `victim`, about to take `hit`: whether every handler allowed it.
pub(in crate::resources) fn damage_asked(runtime: &mut Runtime, victim: u64, hit: Value) -> bool {
    hook(runtime, "Player.OnDamaged", &[json!(victim), hit])
}

/// `Player.OnJoining` for `player`.
pub(in crate::resources) fn joining(runtime: &mut Runtime, player: u64) {
    hook(runtime, "Player.OnJoining", &[json!(player)]);
}

/// `Player.OnLeft` for `player`, who is no longer among the players: what the handlers' object
/// still reads comes with it.
pub(in crate::resources) fn leaving(runtime: &mut Runtime, player: &ScriptPlayer, reason: &str) {
    hook(
        runtime,
        "Player.OnLeft",
        &[
            json!(player.id),
            json!(reason),
            json!(player.name),
            json!(account_word(player.account.as_deref())),
        ],
    );
}

/// A player's account as scripts read it (`player.Account`): `account:<id>`.
fn account_word(account: Option<&str>) -> Option<String> {
    account.map(|account| format!("account:{account}"))
}

/// `Command.OnReply`: a command `player` ran has `text` for them.
pub(in crate::resources) fn reply(runtime: &mut Runtime, player: u64, text: &str) {
    hook(runtime, "Command.OnReply", &[json!(player), json!(text)]);
}

/// Whether anything listens to a street proposal.
pub(in crate::resources) fn street_heard(runtime: &Runtime) -> bool {
    runtime.listens_to("Streets.OnProposed")
}

/// Put one street proposal of `player`'s game to the resources: `Streets.OnProposed`, which a
/// handler may refuse. Whether it was refused.
pub(in crate::resources) fn street(runtime: &mut Runtime, event: &Event, player: u64) -> bool {
    let proposal = event.args.first().cloned().unwrap_or(Value::Null);
    !hook(runtime, "Streets.OnProposed", &[json!(player), proposal])
}

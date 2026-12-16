// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's side of the scripting API's `Player`, `Fight`, `World` and `Streets`
//! (docs/design/SCRIPT-API.md, 3.1 and 3.10 to 3.12; their Lua is `romevi-script`'s
//! `api/player.lua`, `fight.lua`, `world.lua` and `streets.lua`).
//!
//! - **What the server keeps of a player for scripts** ([`Book`]): whether they are spawned
//!   (their game confirmed a spawn, until they are despawned, spawned again or their game
//!   reconnects), their team, and the weapon and armour resources gave them. The weapon and the
//!   armour are ordered to the player's game at once (`romevi:giveWeapon`, `romevi:armour`) and
//!   again after each spawn it confirms, so a game that reconnected or respawned has them. A
//!   death takes the armour; the weapon stays until a resource takes it.
//! - **The primitives** the class files build on, added to each server resource's `P`
//!   ([`install`]).
//! - **The hooks** ([`fire`], [`street`]): what the server tells resources as the old events is
//!   also fired as the new hooks, `Player.OnDamaged`, `World.OnExplosion` and the rest.
use romevi_script::{Runtime, ScriptPlayer, mlua};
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
    match made {
        Ok(()) => (true, None),
        Err("no such player") => (false, Some("gone")),
        Err(_) => (false, Some("dead")),
    }
}

#[cfg(test)]
mod money_tests;
#[cfg(test)]
mod seat_tests;
#[cfg(test)]
mod start_tests;
#[cfg(test)]
mod tests;

/// To a player's game: give its player this weapon (a `WEAPONSPEC_` key) and put it in hand.
const GIVE_WEAPON: &str = "romevi:giveWeapon";
/// To a player's game: set its player's armour.
const ARMOUR: &str = "romevi:armour";
/// The most armour a resource sets.
const MAX_ARMOUR: i64 = 100;

/// A player's weapon and armour, as resources gave them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Kit {
    weapon: Option<u32>,
    armour: i64,
}

/// What the server keeps of the players for the scripting API.
#[derive(Debug, Default)]
pub(in crate::resources) struct Book {
    spawned: BTreeSet<u64>,
    /// Each player's team, and the resource that set it (its teams go when it stops).
    teams: BTreeMap<u64, (String, String)>,
    kits: BTreeMap<u64, Kit>,
    /// Orders to players' games, until the host queues them.
    orders: Vec<(u64, Event)>,
    /// Players a removal (kick, ban) was ordered for: they leave as `'kicked'`.
    kicked: BTreeSet<u64>,
}

pub(in crate::resources) type Players = Arc<Mutex<Book>>;

fn book(players: &Players) -> std::sync::MutexGuard<'_, Book> {
    players.lock().unwrap_or_else(|e| e.into_inner())
}

impl Book {
    fn order(&mut self, player: u64, name: &str, value: Value) {
        if let Ok(event) = Event::new(name, vec![value]) {
            // A game that stopped taking orders loses the oldest, never the server its memory.
            if self.orders.len() >= 1024 {
                self.orders.remove(0);
            }
            self.orders.push((player, event));
        }
    }

    /// The orders that give player `id`'s game what it should have.
    fn kit_orders(&mut self, id: u64) {
        let kit = self.kits.get(&id).copied().unwrap_or_default();
        if let Some(weapon) = kit.weapon {
            self.order(id, GIVE_WEAPON, json!(weapon));
        }
        if kit.armour > 0 {
            self.order(id, ARMOUR, json!(kit.armour));
        }
    }
}

/// Player `id` is gone: the server forgets what it kept.
pub(in crate::resources) fn left(players: &Players, id: u64) -> bool {
    let mut book = book(players);
    book.spawned.remove(&id);
    book.teams.remove(&id);
    book.kits.remove(&id);
    book.orders.retain(|(player, _)| *player != id);
    book.kicked.remove(&id)
}

/// Whether player `id`'s game confirmed a spawn (and they were not taken out since).
pub(in crate::resources) fn is_spawned(players: &Players, id: u64) -> bool {
    book(players).spawned.contains(&id)
}

/// Player `id`'s game reconnected: they are not in the world until spawned again.
pub(in crate::resources) fn reconnected(players: &Players, id: u64) {
    book(players).spawned.remove(&id);
}

/// Player `id` is out of the world until a spawn is confirmed (despawned, or spawned again).
pub(in crate::resources) fn despawned(players: &Players, id: u64) {
    book(players).spawned.remove(&id);
}

/// Player `id`'s game confirmed a spawn: they are in the world, and their game is given their
/// weapon and armour again.
pub(in crate::resources) fn spawned(players: &Players, id: u64) {
    let mut book = book(players);
    book.spawned.insert(id);
    book.kit_orders(id);
}

/// A removal was ordered for player `id`.
pub(in crate::resources) fn kicked(players: &Players, id: u64) {
    book(players).kicked.insert(id);
}

/// A fight rule passed on to the referee: a team is kept here too, for `player:GetTeam`.
pub(in crate::resources) fn rule(
    players: &Players,
    resource: &str,
    rule: &romevi_script::FightRule,
) {
    if let romevi_script::FightRule::Team { player, team } = rule {
        let mut book = book(players);
        match team {
            Some(team) => {
                book.teams
                    .insert(*player, (team.clone(), resource.to_owned()));
            }
            None => {
                book.teams.remove(player);
            }
        }
    }
}

/// Resource `name` stopped: the teams it set go, as the referee's do.
pub(in crate::resources) fn stopped(players: &Players, name: &str) {
    book(players)
        .teams
        .retain(|_, (_, resource)| resource != name);
}

/// The orders to players' games waiting to be queued.
pub(in crate::resources) fn orders(players: &Players) -> Vec<(u64, Event)> {
    std::mem::take(&mut book(players).orders)
}

/// Add the primitives of the classes to every server resource of `runtime`.
pub(in crate::resources) fn install(
    runtime: &mut Runtime,
    players: Players,
    world: Option<Weak<crate::app::Hub>>,
) {
    runtime.also_configure(move |name, lua| primitives(name, lua, &players, world.as_ref()));
}

fn primitives(
    name: &str,
    lua: &mlua::Lua,
    players: &Players,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let p = romevi_script::primitives(lua)?;
    let id = |value: i64| u64::try_from(value).unwrap_or(0);
    let shared = Arc::clone(players);
    p.set(
        "playerSpawned",
        lua.create_function(move |_, player: i64| Ok(book(&shared).spawned.contains(&id(player))))?,
    )?;
    // A spawn or a despawn ordered: not in the world until their game confirms (at once, not
    // only once the order went out).
    let shared = Arc::clone(players);
    p.set(
        "playerOut",
        lua.create_function(move |_, player: i64| {
            book(&shared).spawned.remove(&id(player));
            Ok(())
        })?,
    )?;
    let shared = Arc::clone(players);
    p.set(
        "playerTeam",
        lua.create_function(move |_, player: i64| {
            Ok(book(&shared)
                .teams
                .get(&id(player))
                .map(|(team, _)| team.clone()))
        })?,
    )?;
    let (shared, owner) = (Arc::clone(players), name.to_owned());
    p.set(
        "setPlayerTeam",
        lua.create_function(move |_, (player, team): (i64, Option<String>)| {
            rule(
                &shared,
                &owner,
                &romevi_script::FightRule::Team {
                    player: id(player),
                    team,
                },
            );
            Ok(())
        })?,
    )?;
    let shared = Arc::clone(players);
    p.set(
        "playerKit",
        lua.create_function(move |_, player: i64| {
            let kit = book(&shared)
                .kits
                .get(&id(player))
                .copied()
                .unwrap_or_default();
            Ok((kit.weapon, kit.armour))
        })?,
    )?;
    let shared = Arc::clone(players);
    p.set(
        "setPlayerWeapon",
        lua.create_function(move |_, (player, weapon): (i64, Option<i64>)| {
            let (player, weapon) = (id(player), weapon.map(|key| key as u32));
            let mut book = book(&shared);
            book.kits.entry(player).or_default().weapon = weapon;
            // Taken: the server no longer gives it. This build of the game has no way to
            // take one weapon from a ped, so the game keeps what it was given.
            if let Some(weapon) = weapon {
                book.order(player, GIVE_WEAPON, json!(weapon));
            }
            Ok(())
        })?,
    )?;
    let shared = Arc::clone(players);
    p.set(
        "setPlayerArmour",
        lua.create_function(move |_, (player, armour): (i64, i64)| {
            let (player, armour) = (id(player), armour.clamp(0, MAX_ARMOUR));
            let mut book = book(&shared);
            book.kits.entry(player).or_default().armour = armour;
            book.order(player, ARMOUR, json!(armour));
            Ok(())
        })?,
    )?;
    let world = world.cloned();
    seats(lua, &p, world.as_ref())?;
    money(lua, &p, world.as_ref())?;
    let server = world.clone();
    p.set(
        "setPlayerHealth",
        lua.create_function(move |_, (player, health): (i64, f32)| {
            let Some(shared) = server.as_ref().and_then(Weak::upgrade) else {
                return Ok((false, Some("gone")));
            };
            Ok(set_health(&shared, id(player), health))
        })?,
    )?;
    let server = world.clone();
    p.set(
        "worldSetting",
        lua.create_function(move |_, setting: String| {
            let shared = server.as_ref().and_then(Weak::upgrade);
            Ok(match setting.as_str() {
                "sv_maxclients" => shared.map(|shared| {
                    shared
                        .capacity
                        .load(std::sync::atomic::Ordering::Acquire)
                        .to_string()
                }),
                "sv_hostname" => shared.map(|shared| shared.name()),
                _ => crate::world::default_of(&setting),
            })
        })?,
    )?;
    let (server, owner) = (world, name.to_owned());
    p.set(
        "streetModel",
        lua.create_function(move |_, (model, allowed): (i64, bool)| {
            if let Some(shared) = server.as_ref().and_then(Weak::upgrade) {
                shared.set_street_model_allowed(&owner, Some(model as u64), allowed);
            }
            Ok(true)
        })?,
    )?;
    Ok(())
}

/// A player's seat, from the server's own seats, and the orders `player:PutInVehicle` and
/// `player:LeaveVehicle` give: `P.playerSeat(id)` (the vehicle's id and the seat, or
/// nothing), `P.putPlayerIn(id, vehicle, seat)` (`true`, or `false` and a reason) and
/// `P.takePlayerOut(id)` (whether they sat in one). Only with the server's world.
fn seats(
    lua: &mlua::Lua,
    p: &mlua::Table,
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
    let w = world.clone();
    p.set(
        "playerSeat",
        lua.create_function(move |_, id: i64| {
            let seat = player(id)
                .zip(w.upgrade())
                .and_then(|(id, shared)| shared.vehicle_of(id));
            Ok((
                seat.map(|(vehicle, _)| u64::from(vehicle.get())),
                seat.map(|(_, seat)| seat),
            ))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "putPlayerIn",
        lua.create_function(move |_, (id, vehicle, seat): (i64, i64, i8)| {
            let gone = (false, Some("gone"));
            let (Some(id), Some(vehicle), Some(shared)) = (
                player(id),
                u64::try_from(vehicle).ok().and_then(super::entity::entity),
                w.upgrade(),
            ) else {
                return Ok(gone);
            };
            let (now, requires_spawn) = (std::time::Instant::now(), shared.requires_spawn());
            Ok(super::entity::answer(shared.decide(|world| {
                world.put_in_vehicle(id, (vehicle, seat), now, requires_spawn)
            })))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "takePlayerOut",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = player(id).zip(w.upgrade()) else {
                return Ok(false);
            };
            Ok(shared.vehicle_of(id).is_some_and(|(vehicle, _)| {
                shared
                    .decide(|world| world.take_out_of_vehicle(id, vehicle).ok_or(()))
                    .is_ok()
            }))
        })?,
    )?;
    Ok(())
}

/// The money of portal accounts (`crate::world::money`), each named as `player.Account` gives it:
/// `P.money(account)` its cash and bank (nothing when the server never saw it),
/// `P.playerMoney(account)` a player's (their start amounts the first time), and
/// `P.changeMoney(account, change, purse, amount, second, player)` (`change` `'set'`, `'add'`,
/// `'remove'` of `purse`, `'deposit'`, `'withdraw'`, or `'both'` to `amount` and `second`;
/// `player` when the account is a player's, which starts at the start amounts): `true`, or
/// `false` and a reason. A reason `'storage'` is the database failing. Only with the server's
/// world.
fn money(
    lua: &mlua::Lua,
    p: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    use crate::world::money::{Balances, Cause, Change, Purse, account_key};
    let Some(world) = world else {
        return Ok(());
    };
    // The server and the account's key, or the reason there are none.
    let open = |world: &Weak<crate::app::Hub>, account: &str| {
        let shared = world.upgrade().ok_or("gone")?;
        let key = account_key(account).ok_or("gone")?.to_owned();
        Ok::<_, &'static str>((shared, key))
    };
    let w = world.clone();
    p.set(
        "money",
        lua.create_function(move |_, account: String| {
            let (shared, key) = match open(&w, &account) {
                Ok(found) => found,
                Err(why) => return Ok((None, None, Some(why))),
            };
            Ok(match shared.money().balances(&key) {
                Ok(Some(balances)) => (Some(balances.cash), Some(balances.bank), None),
                Ok(None) => (None, None, None),
                Err(why) => (None, None, Some(why.word())),
            })
        })?,
    )?;
    let w = world.clone();
    p.set(
        "playerMoney",
        lua.create_function(move |_, account: String| {
            let (shared, key) = match open(&w, &account) {
                Ok(found) => found,
                Err(why) => return Ok((None, None, Some(why))),
            };
            let start = shared.money_settings().start;
            Ok(match shared.money().seen(&key, start) {
                Ok(balances) => (Some(balances.cash), Some(balances.bank), None),
                Err(why) => (None, None, Some(why.word())),
            })
        })?,
    )?;
    let w = world.clone();
    p.set(
        "changeMoney",
        lua.create_function(
            move |_,
                  (account, change, purse, amount, second, player): (
                String,
                String,
                Option<String>,
                i64,
                Option<i64>,
                bool,
            )| {
                let (shared, key) = match open(&w, &account) {
                    Ok(found) => found,
                    Err(why) => return Ok((false, Some(why))),
                };
                let purse = purse.as_deref().and_then(Purse::parse);
                let change = match (change.as_str(), purse) {
                    ("set", Some(purse)) => Change::Set(purse, amount),
                    ("add", Some(purse)) => Change::Add(purse, amount),
                    ("remove", Some(purse)) => Change::Remove(purse, amount),
                    ("deposit", _) => Change::Deposit(amount),
                    ("withdraw", _) => Change::Withdraw(amount),
                    ("both", _) => Change::Both(Balances {
                        cash: amount,
                        bank: second.unwrap_or(0),
                    }),
                    _ => return Err(mlua::Error::runtime("changeMoney: no such change")),
                };
                let start = player.then(|| shared.money_settings().start);
                Ok(
                    match shared.money().change(&key, start, change, Cause::Script) {
                        Ok(_) => (true, None),
                        Err(why) => (false, Some(why.word())),
                    },
                )
            },
        )?,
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
        "romevi:playerDamaged" => {
            hook(runtime, "Player.OnDamaged", &[json!(source), first]);
        }
        "romevi:playerDied" => {
            if let Some(kit) = book(players).kits.get_mut(&source) {
                kit.armour = 0;
            }
            hook(runtime, "Player.OnDied", &[json!(source), first]);
        }
        "romevi:explosion" => {
            hook(runtime, "World.OnExplosion", &[first, json!(source)]);
        }
        "romevi:projectile" => {
            hook(runtime, "World.OnProjectile", &[json!(source), first]);
        }
        "romevi:fire" => {
            hook(runtime, "World.OnFire", &[first, json!(source)]);
        }
        _ => {}
    }
}

/// What `Player.OnMoneyChanged` and `Player.OnMoneyChanging` hand over about one balance.
fn money_change(
    purse: crate::world::money::Purse,
    old: i64,
    new: i64,
    cause: crate::world::money::Cause,
) -> Value {
    json!({ "account": purse.name(), "old": old, "new": new, "cause": cause.name() })
}

/// `Player.OnMoneyChanged`: a balance of `player`'s account changed.
pub(in crate::resources) fn money_changed(
    runtime: &mut Runtime,
    player: u64,
    changed: &crate::world::money::Changed,
) {
    hook(
        runtime,
        "Player.OnMoneyChanged",
        &[
            json!(player),
            money_change(changed.purse, changed.old, changed.new, changed.cause),
        ],
    );
}

/// `Player.OnMoneyChanging`, once for each balance that goes from `old` to `new`: whether every
/// handler allowed it. Every handler runs, also after one refused.
pub(in crate::resources) fn money_asked(
    runtime: &mut Runtime,
    player: u64,
    old: crate::world::money::Balances,
    new: crate::world::money::Balances,
    cause: crate::world::money::Cause,
) -> bool {
    let mut allowed = true;
    for purse in [
        crate::world::money::Purse::Cash,
        crate::world::money::Purse::Bank,
    ] {
        if old.of(purse) != new.of(purse) {
            let change = money_change(purse, old.of(purse), new.of(purse), cause);
            allowed &= hook(runtime, "Player.OnMoneyChanging", &[json!(player), change]);
        }
    }
    allowed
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
            json!(player.account.as_ref().map(|a| format!("account:{a}"))),
        ],
    );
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

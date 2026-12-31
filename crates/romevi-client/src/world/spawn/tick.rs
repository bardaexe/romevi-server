// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders carried out on the game's main thread, once the game is in free roam in the
//! server's world.

use romevi_game::image::Image;
use romevi_game::spawn::{Creation, Progress};
use serde_json::{Value, json};

use crate::game::disarm::{Step, Taking};
use crate::game::{Game, NamedNative, native};

use super::arrival::{self, Arrival, How};
use super::footing::{self, Search};
use super::orders::{DONE, GIVING, KEPT, ORDERS, Order, TAKING, WAIT_LOG_EVERY, WAIT_LOGGED};

/// Put `entity` at `position`.
pub(super) fn place(entity: &Value, position: &[f64; 3]) -> (&'static NamedNative, Vec<Value>) {
    (
        native!("SET_ENTITY_COORDS"),
        vec![
            entity.clone(),
            json!({"x": position[0], "y": position[1], "z": position[2]}),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
        ],
    )
}

/// The natives that carry an order out, in order, given the player's ped. A teleport's is the
/// near one's; a far one goes in stages (`travel`).
pub(super) fn steps(order: &Order, ped: &Value) -> Vec<(&'static NamedNative, Vec<Value>)> {
    let place = |position: &[f64; 3]| place(ped, position);
    match order {
        Order::Spawn {
            position, heading, ..
        } => vec![
            // Back to life first, if dead (a respawn); it does nothing to the living.
            (native!("RESURRECT_PED"), vec![ped.clone()]),
            place(position),
            // The game's headings are radians.
            (
                native!("SET_ENTITY_HEADING"),
                vec![ped.clone(), json!(heading)],
            ),
        ],
        Order::Teleport { position, heading } => {
            let mut steps = vec![place(position)];
            // Turned after it is placed, in radians.
            steps.extend(heading.map(|heading| {
                (
                    native!("SET_ENTITY_HEADING"),
                    vec![ped.clone(), json!(heading)],
                )
            }));
            steps
        }
        Order::Armour { amount } => {
            vec![(native!("SET_PED_ARMOUR"), vec![ped.clone(), json!(amount)])]
        }
        // Given by the game's give task ([`give`]); this puts it in hand after.
        Order::Weapon { weapon } => vec![select(ped, *weapon)],
        // Taken over some frames ([`taking`]).
        Order::TakeWeapon { .. } => Vec::new(),
    }
}

/// Put `weapon` in `ped`'s hand.
pub(super) fn select(ped: &Value, weapon: u32) -> (&'static NamedNative, Vec<Value>) {
    (
        native!("SET_CURRENT_PED_WEAPON"),
        vec![
            ped.clone(),
            json!(weapon),
            json!(true),
            json!(0),
            json!(false),
            json!(false),
            json!(0),
        ],
    )
}

/// A ped as natives give it (a handle's hex digits) as the give task takes it.
pub(super) fn guid(ped: &Value) -> Option<u128> {
    u128::from_str_radix(ped.as_str()?, 16).ok()
}

/// Start giving `weapon` to `ped` (this game's player): this build gives a weapon only by the
/// game's give task, `VI_GIVE_ITEM_TO_PED_ASYNC` (`romevi_game::spawn`). A give already going is
/// replaced; one the game refuses is put in hand all the same, in case the player has it.
///
/// # Safety
/// As [`tick`].
pub(super) unsafe fn give(image: &Image, ped: &Value, weapon: u32) -> Result<(), String> {
    let started = guid(ped)
        .ok_or_else(|| "the player's ped is not a handle".to_owned())
        // SAFETY: the caller's promise; `guid` is this game's player's ped.
        .and_then(|guid| unsafe { Creation::give(image, guid, weapon) }.map_err(|e| e.to_string()));
    match started {
        Ok(task) => {
            if let Ok(mut giving) = GIVING.lock() {
                *giving = Some((task, weapon, ped.clone()));
            }
            Ok(())
        }
        Err(error) => {
            tracing::info!(
                "weapon {weapon:08X} not given ({error}); put in hand if the player has it"
            );
            let (native, args) = select(ped, weapon);
            // SAFETY: the caller's promise.
            unsafe { crate::game::natives::run(image, native, &args) }.map(|_| ())
        }
    }
}

/// Follow the give going, if any: once the game has given the weapon, put it in hand.
///
/// # Safety
/// As [`tick`].
pub(super) unsafe fn giving(image: &Image) {
    let Ok(mut giving) = GIVING.lock() else {
        return;
    };
    let Some((task, weapon, ped)) = giving.as_mut() else {
        return;
    };
    // SAFETY: the caller's promise.
    match unsafe { task.poll(image) } {
        Progress::Waiting => return,
        Progress::Done(_) => tracing::info!("given the weapon the server chose"),
        Progress::Failed(error) => {
            tracing::info!(
                "weapon {weapon:08X} not given ({error}); put in hand if the player has it"
            );
        }
    }
    let (native, args) = select(ped, *weapon);
    // SAFETY: the caller's promise.
    if let Err(error) = unsafe { crate::game::natives::run(image, native, &args) } {
        tracing::info!("weapon {weapon:08X} not put in hand: {error}");
    }
    *giving = None;
}

/// Start taking `weapon` from `ped` (this game's player).
pub(super) fn take(ped: &Value, weapon: u32) -> Result<(), String> {
    let ped = guid(ped).ok_or_else(|| "the player's ped is not a handle".to_owned())?;
    if let Ok(mut taking) = TAKING.lock() {
        taking.retain(|taken| taken.weapon != weapon);
        taking.push(Taking::new(weapon, ped));
    }
    Ok(())
}

/// Follow the weapons being taken, until the player has none of them. One the game is still
/// giving is taken once it is there.
fn taking(game: &Game) {
    let coming = GIVING
        .lock()
        .ok()
        .and_then(|giving| giving.as_ref().map(|(_, weapon, _)| *weapon));
    if let Ok(mut taking) = TAKING.lock() {
        let now = std::time::Instant::now();
        taking.retain_mut(|taken| {
            coming == Some(taken.weapon) || taken.run(game, now) == Step::Going
        });
    }
}

/// Say why an order waits, every few seconds at most.
pub(super) fn waits(why: &str) {
    if let Ok(mut logged) = WAIT_LOGGED.lock()
        && logged.is_none_or(|at| at.elapsed() >= WAIT_LOG_EVERY)
    {
        *logged = Some(std::time::Instant::now());
        tracing::info!("an order of the server waits: {why}");
    }
}

/// Orders not carried out yet go back to the front, in their order, before any that came
/// meanwhile; past [`KEPT`] the oldest go.
pub(super) fn keep(waiting: impl DoubleEndedIterator<Item = Order>) {
    if let Ok(mut orders) = ORDERS.lock() {
        for order in waiting.rev() {
            orders.push_front(order);
        }
        while orders.len() > KEPT {
            orders.pop_front();
        }
    }
}

/// Carry out what the server ordered. Once per frame, from the features' tick. `in_world`:
/// the game is in free roam in the server's world. Until then the orders wait: the game's
/// story would move the player on, and the server would not count the spawn.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub unsafe fn tick(image: &Image, in_world: bool) {
    // SAFETY: the caller's promise, passed on; `game` is dropped before this returns.
    let game = unsafe { Game::new(image) };
    // SAFETY: as above.
    unsafe { super::own_respawn::tick(&game, std::time::Instant::now()) };
    super::arrival::tick(&game);
    super::travel::tick(&game, in_world);
    if in_world {
        // SAFETY: the caller's promise, passed on.
        unsafe { giving(image) };
        taking(&game);
    }
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    if batch.is_empty() {
        return;
    }
    if !in_world {
        waits("the game is not in free roam in the server's world yet");
        keep(batch.into_iter());
        return;
    }
    let mut batch = batch.into_iter();
    while let Some(order) = batch.next() {
        let how = how(&game, &order);
        // SAFETY: the caller's promise, passed on.
        let done = unsafe { carry_out(image, &game, &order, how) };
        match (done, order) {
            // Arriving: answered once it landed (`arrival`).
            (Ok(()), Order::Spawn { .. }) if how != How::Plain => {
                decided(crate::platform::telemetry::decision::RESPAWN);
            }
            (Ok(()), Order::Spawn { token, .. }) => {
                tracing::info!("placed at the spawn the server chose");
                arrival::placed_at_once();
                decided(crate::platform::telemetry::decision::RESPAWN);
                if let Ok(mut done) = DONE.lock() {
                    done.push(token);
                }
            }
            (Ok(()), Order::Teleport { .. }) => {
                decided(crate::platform::telemetry::decision::POSITION_SET)
            }
            (Ok(()), Order::Weapon { .. } | Order::TakeWeapon { .. } | Order::Armour { .. }) => {}
            // Not in the world yet: this order and those after it are tried again next frame.
            (Err(error), order) => {
                waits(&error);
                keep(std::iter::once(order).chain(batch));
                return;
            }
        }
    }
}

/// How `order` arrives: a spawn as [`arrival::how`] says, from where the player is now (far when
/// the game does not say, or in mid-air after a lost connection); anything else is carried out at once.
fn how(game: &Game, order: &Order) -> How {
    let Order::Spawn { position, .. } = order else {
        return How::Plain;
    };
    let to = position.map(|value| value as f32);
    let ped = game.ped();
    let near = ped.as_ref().is_some_and(|ped| {
        let from = super::travel::whereabouts(game, ped);
        let near = from.is_some_and(|from| !super::trip::far(from, to));
        // Back in mid-air: the way down to the ground is not to be seen.
        near && (!arrival::is_back() || footing::stands(to, footing::under(game, ped, to)))
    });
    arrival::how(!near)
}

/// Carry out one order on the player's ped; `how`: how a spawn arrives ([`arrive`]).
///
/// # Safety
/// As [`tick`].
unsafe fn carry_out(image: &Image, game: &Game, order: &Order, how: How) -> Result<(), String> {
    // SAFETY: the caller's promise.
    let ped = unsafe { crate::game::natives::run(image, native!("PLAYER_PED_ID"), &[]) }.and_then(
        |results| {
            results
                .into_iter()
                .next()
                .filter(|ped| !ped.is_null())
                .ok_or_else(|| "the player has no ped yet".to_owned())
        },
    )?;
    match order {
        Order::Weapon { weapon } => {
            // Given again: no longer one to take.
            if let Ok(mut taking) = TAKING.lock() {
                taking.retain(|taken| taken.weapon != *weapon);
            }
            // SAFETY: as above.
            unsafe { give(image, &ped, *weapon) }
        }
        Order::TakeWeapon { weapon } => take(&ped, *weapon),
        Order::Teleport { position, heading } => {
            super::travel::start(game, &ped, *position, *heading)
        }
        // SAFETY: as above.
        Order::Spawn { .. } if how != How::Plain => unsafe {
            arrive(image, game, &ped, order, how)
        },
        _ => {
            if matches!(order, Order::Spawn { .. }) {
                super::travel::end(game, "a spawn");
                super::parked::let_go(game);
                crate::world::sky::landed();
            }
            for (native, args) in steps(order, &ped) {
                // SAFETY: as above.
                unsafe { crate::game::natives::run(image, native, &args) }?;
            }
            Ok(())
        }
    }
}

/// Carry out a spawn that arrives as `how` says ([`arrival`]): back to life, the world covered, held at
/// the spawn until landed, and turned to its heading.
///
/// # Safety
/// As [`tick`].
unsafe fn arrive(
    image: &Image,
    game: &Game,
    ped: &Value,
    order: &Order,
    how: How,
) -> Result<(), String> {
    let Order::Spawn {
        position,
        heading,
        token,
    } = order
    else {
        return Ok(());
    };
    // SAFETY: the caller's promise.
    unsafe {
        crate::game::natives::run(image, native!("RESURRECT_PED"), std::slice::from_ref(ped))
    }?;
    // A trip under way lets go first: it may lift a fade of its own, not this spawn's.
    super::travel::end(game, "a spawn");
    // The camera waits in the sky for this spawn, or the loading screen is up: no fade of its own.
    let uncovered = !crate::world::sky::takes_the_arrival();
    let fade = uncovered && how == How::UnderFade;
    if uncovered && how == How::UnderSky {
        crate::world::sky::rise_alone(game);
    }
    crate::world::sky::aim(position.map(|value| value as f32), *heading as f32);
    if fade {
        arrival::fade_out(game);
    }
    let arrival = Arrival {
        token: token.clone(),
        fade,
        heading: *heading as f32,
        footing: arrival::is_back().then(|| Search::new(position.map(|value| value as f32))),
    };
    super::travel::arrive(game, ped, *position, arrival);
    // The game's headings are radians.
    let turn = [ped.clone(), json!(heading)];
    // SAFETY: the caller's promise.
    unsafe { crate::game::natives::run(image, native!("SET_ENTITY_HEADING"), &turn) }.map(|_| ())
}

/// Telemetry: the server decided `decision` about this player.
pub(super) fn decided(decision: u16) {
    use crate::platform::telemetry::{Entity, Record};
    let player = crate::platform::session::current().and_then(|session| match session.status() {
        crate::platform::session::Status::Online { player } => {
            Some(romevi_session::PlayerId::new(player))
        }
        _ => None,
    });
    crate::platform::telemetry::record(Record::Decision {
        decision,
        entity: player.map_or(Entity::None, Entity::Player),
        weapon: 0,
        value: 0.0,
        code: 0,
    });
}

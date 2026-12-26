// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's blast orders carried out once a frame: explosions, projectiles' copies, fires.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use romevi_game::hooks;
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use serde_json::{Value, json};

use crate::game::{Game, NamedNative, native};
use crate::platform::telemetry::{self, Entity, Record};

use super::local::Flying;
use super::local::{BURNING, LAUNCHES, LOCAL, length};
use super::orders::{Claim, ORDERS, Order, Pending, claim};

/// How far a copy is aimed.
pub(super) const COPY_RANGE: f32 = 300.0;

/// A copy is forgotten this long after it left.
pub(super) const COPY_LIFE: Duration = Duration::from_secs(15);

/// While the local player burns, the hooks' policy has them near a blast for this many frames
/// more (renewed every frame they burn).
const BURNING_NEAR_FRAMES: u64 = 10;

/// The telemetry code of an ordered fire: on a player, on a vehicle, or on the ground.
const FIRE_ON_PLAYER: u32 = 1;
const FIRE_ON_VEHICLE: u32 = 2;
const FIRE_ON_GROUND: u32 = 0;
/// A speed below this, in m/s, has no direction worth following.
const STILL_SPEED: f32 = 1e-3;
/// A fire ordered on the ground is not started again where one burns this near, in metres: the
/// server orders a lasting fire again from time to time, and it only lights one that went out.
const ALREADY_BURNING: f32 = 3.0;

pub(super) fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

fn entity_of(player: Option<PlayerId>) -> Entity {
    player.map_or(Entity::None, Entity::Player)
}

/// Carry the server's blast orders out; once a frame, inside `hooks::ordered`. `me` is this
/// player's server id.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>) {
    burning(game);
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    let now = Instant::now();
    for order in batch {
        carry_out(game, me, order, now);
    }
}

/// The local player burning: the game's own burn damage to them is the server's to decide, and
/// the server is told when it starts and stops.
fn burning(game: &Game) {
    if hooks::installed() {
        let burning = game
            .ped()
            .is_some_and(|ped| game.bool(native!("IS_ENTITY_ON_FIRE"), &[ped]));
        if burning {
            let until = hooks::frame() + BURNING_NEAR_FRAMES;
            hooks::with_policy(|policy| policy.blast_near(until));
        }
        if BURNING.swap(burning, Ordering::AcqRel) != burning {
            claim(Pending::Burning(burning));
        }
    }
}

/// One of the server's blast orders shown, and recorded.
fn carry_out(game: &Game, me: Option<PlayerId>, order: Order, now: Instant) {
    match order {
        Order::Explosion {
            kind,
            at,
            scale,
            owner,
            weapon,
            projectile,
        } => {
            explode(game, kind, at, scale, owner, projectile, now);
            telemetry::record(Record::Decision {
                decision: telemetry::decision::EXPLOSION,
                entity: entity_of(owner),
                weapon,
                value: scale,
                code: kind,
            });
        }
        Order::Projectile {
            id,
            owner,
            weapon,
            at,
            velocity,
        } => {
            fly(game, id, owner, weapon, at, velocity, now);
            telemetry::record(Record::Decision {
                decision: telemetry::decision::PROJECTILE,
                entity: Entity::Player(owner),
                weapon,
                value: length(velocity),
                code: 0,
            });
        }
        Order::Fire {
            at,
            owner,
            player,
            vehicle,
            weapon,
        } => {
            ignite(game, at, player, EntityId::new(vehicle), me, now);
            telemetry::record(Record::Decision {
                decision: telemetry::decision::FIRE,
                entity: entity_of(player.or(owner)),
                weapon,
                value: 0.0,
                code: match (player, vehicle) {
                    (Some(_), _) => FIRE_ON_PLAYER,
                    (None, 1..) => FIRE_ON_VEHICLE,
                    (None, 0) => FIRE_ON_GROUND,
                },
            });
        }
        Order::FireOut { at, radius } => put_out(game, at, radius),
        Order::Refused { claim, code } => telemetry::record(Record::Decision {
            decision: match claim {
                Claim::Explosion => telemetry::decision::EXPLOSION_REFUSED,
                Claim::Projectile => telemetry::decision::PROJECTILE_REFUSED,
                Claim::Fire => telemetry::decision::FIRE_REFUSED,
            },
            entity: Entity::None,
            weapon: 0,
            value: 0.0,
            code,
        }),
    }
}

/// The natives' arguments for an ordered explosion: owned by `owner`'s stand-in when given.
pub(crate) fn explosion_args(
    owner: Option<&Value>,
    kind: u32,
    at: [f32; 3],
    scale: f32,
) -> (&'static NamedNative, Vec<Value>) {
    let tail = [
        json!(kind),
        json!(scale),
        json!(true),
        json!(false),
        json!(1.0),
    ];
    match owner {
        Some(owner) => (
            native!("ADD_OWNED_EXPLOSION"),
            [owner.clone(), vector(at)]
                .into_iter()
                .chain(tail)
                .collect(),
        ),
        None => (
            native!("ADD_EXPLOSION"),
            [vector(at)].into_iter().chain(tail).collect(),
        ),
    }
}

/// The natives' arguments for a copy of a launch, from `owner` (its stand-in).
pub(crate) fn copy_args(
    owner: &Value,
    weapon: u32,
    at: [f32; 3],
    velocity: [f32; 3],
) -> Vec<Value> {
    let speed = length(velocity);
    let unit = if speed > STILL_SPEED {
        velocity.map(|c| c / speed)
    } else {
        [0.0, 0.0, 1.0]
    };
    let end: [f32; 3] = std::array::from_fn(|i| at[i] + unit[i] * COPY_RANGE);
    vec![
        vector(at),
        vector(end),
        json!(0),
        json!(true),
        json!(weapon),
        owner.clone(),
        json!(false),
        json!(speed.max(1.0)),
        json!(false),
    ]
}

fn explode(
    game: &Game,
    kind: u32,
    at: [f32; 3],
    scale: f32,
    owner: Option<PlayerId>,
    projectile: u64,
    now: Instant,
) {
    let stand_in = owner
        .and_then(crate::world::registry::stand_in)
        .map(crate::game::entity);
    // Without the hooks the local player's share of it could not be withheld: it is only shown,
    // and the server's damage orders are all the harm it does.
    let scale = if hooks::installed() { scale } else { 0.0 };
    let (native, args) = explosion_args(stand_in.as_ref(), kind, at, scale);
    game.run(native, &args);
    let Ok(mut local) = LOCAL.lock() else {
        return;
    };
    local.remember(at, true, now);
    if projectile == 0 {
        return;
    }
    // The copy it detonates goes; the thrower's other copies, if any, fly on.
    let Some(i) = local.copies.iter().position(|c| c.id == projectile) else {
        return;
    };
    let copy = local.copies.remove(i);
    let others = local.copies.iter().any(|c| c.owner == copy.owner);
    drop(local);
    if !others && let Some(stand_in) = crate::world::registry::stand_in(copy.owner) {
        game.run(
            native!("_REMOVE_ALL_PROJECTILES_OWNED_BY_PED"),
            &[crate::game::entity(stand_in)],
        );
    }
}

fn fly(
    game: &Game,
    id: u64,
    owner: PlayerId,
    weapon: u32,
    at: [f32; 3],
    velocity: [f32; 3],
    now: Instant,
) {
    // Only from the thrower's stand-in: a copy with no owner here could not be told from a
    // projectile of this game's own, and its blast would be claimed.
    let Some(stand_in) = crate::world::registry::stand_in(owner) else {
        return;
    };
    game.run(
        native!("SHOOT_SINGLE_BULLET_BETWEEN_COORDS"),
        &copy_args(&crate::game::entity(stand_in), weapon, at, velocity),
    );
    if let Ok(mut local) = LOCAL.lock() {
        if local.copies.len() == LAUNCHES {
            local.copies.remove(0);
        }
        local.copies.push(Flying {
            id,
            owner,
            at,
            velocity,
            left: now,
        });
    }
}

fn ignite(
    game: &Game,
    at: [f32; 3],
    player: Option<PlayerId>,
    vehicle: Option<EntityId>,
    me: Option<PlayerId>,
    now: Instant,
) {
    let entity = match (player, vehicle) {
        (Some(player), _) if Some(player) == me => game.ped(),
        (Some(player), _) => crate::world::registry::stand_in(player).map(crate::game::entity),
        (None, Some(vehicle)) => crate::world::registry::vehicle(vehicle).map(crate::game::entity),
        (None, None) => None,
    };
    match entity {
        Some(entity) => {
            game.run(
                native!("START_ENTITY_FIRE"),
                &[entity, json!(1.0), json!(0), json!(0)],
            );
        }
        // Burning players not shown here burn nowhere; a shared vehicle this game has no copy
        // of burns where it is said to be, unless it burns there already.
        None if player.is_none() => {
            let burning = game
                .int(native!("GET_NUMBER_OF_FIRES_IN_RANGE"), &burning_args(at))
                .is_some_and(|fires| fires > 0);
            if !burning {
                game.run(
                    native!("START_SCRIPT_FIRE"),
                    &[vector(at), json!(1.0), json!(""), json!(1.0), json!(0)],
                );
            }
        }
        None => {}
    }
    if let Ok(mut local) = LOCAL.lock() {
        local.remember(at, false, now);
    }
}

/// `GET_NUMBER_OF_FIRES_IN_RANGE`'s arguments: the fires within [`ALREADY_BURNING`] of `at`.
pub(super) fn burning_args(at: [f32; 3]) -> [Value; 2] {
    [vector(at), json!(ALREADY_BURNING)]
}

/// `STOP_FIRE_IN_RANGE`'s arguments: every fire within `radius` of `at`.
pub(super) fn put_out_args(at: [f32; 3], radius: f32) -> [Value; 2] {
    [vector(at), json!(radius)]
}

/// The server put out what burns within `radius` of `at`: the game's fires there go out, and
/// this game forgets them.
fn put_out(game: &Game, at: [f32; 3], radius: f32) {
    game.run(native!("STOP_FIRE_IN_RANGE"), &put_out_args(at, radius));
    if let Ok(mut local) = LOCAL.lock() {
        local.forget(at, radius);
    }
}

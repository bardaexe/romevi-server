// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fights between players, this game's side: what it reports, and the server's orders it
//! carries out. The server is the referee (`romevi-server` `fights.rs`); this game never decides
//! damage.
//!
//! - **Reports.** [`report`] queues a shot of the local player's, with what it hit; the session
//!   thread sends it (`fight.shot`) with the server's time of what the game was showing. The game
//!   hooks feed it (`crate::combat::hits`), when `ROMEVI_GAME_HOOKS` is on.
//! - **Orders.** `Order::Damage` is shown as a hit the game plays (`crate::combat::shown`): on
//!   the local player, and on a stand-in, which this game cannot hurt otherwise; the health is
//!   the server's afterwards, and so is the armour (the order's `armour`) of the local player and
//!   of a shared ped's copies, and a death is the server's alone. `Order::Refused` says a hit
//!   was not taken. Both are recorded for telemetry.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::packet::{Hit, ToServer};
use serde_json::Value;

use crate::combat::markers;
use crate::combat::shown::{self, Settle};
use crate::game::Game;
use crate::platform::telemetry::{self, Entity, Record};

/// Orders and reports kept between frames.
const KEPT: usize = 64;

/// An order of the server's.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    Damage {
        target: PlayerId,
        attacker: Option<PlayerId>,
        weapon: u32,
        damage: f32,
        health: f32,
        dead: bool,
        bone: u32,
        /// The target's armour, the server's (a player's or a shared ped's).
        armour: Option<f32>,
        /// A fire's damage.
        burnt: bool,
    },
    Refused {
        target: PlayerId,
        code: u32,
    },
}

static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());
/// The local player's health held at the server's after a hit ([`Settle`]).
static SETTLE: Mutex<Option<Settle>> = Mutex::new(None);
/// Shots waiting for the session thread, and whether each still needs its time.
static REPORTS: Mutex<VecDeque<Report>> = Mutex::new(VecDeque::new());
/// When a hit was last shown on each player's stand-in.
static STAND_IN_HITS: Mutex<Option<BTreeMap<PlayerId, Instant>>> = Mutex::new(None);

/// A shot of the local player's, or of a shared ped this game simulates, as the game saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Report {
    pub weapon: u32,
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    pub hit: Option<Hit>,
    /// The shared ped that shot; none: the local player.
    pub shooter: Option<EntityId>,
    /// The pull of the trigger it belongs to (`crate::combat::ammo`); 0 for a shared ped's.
    pub pull: u8,
}

/// The server's order, if it is a fight's and every value is one the game takes.
pub(crate) fn read(order: &romevi_session::Order) -> Option<Order> {
    let id = |id: u64| (id != 0).then(|| PlayerId::new(id));
    let number = |n: f32| n.is_finite().then_some(n);
    match order {
        romevi_session::Order::Damage(damage) => Some(Order::Damage {
            target: id(damage.target)?,
            attacker: id(damage.attacker),
            weapon: damage.weapon,
            damage: number(damage.damage)?.max(0.0),
            health: number(damage.health)?.max(0.0),
            dead: damage.dead,
            bone: damage.bone,
            armour: match damage.armour {
                Some(armour) => Some(number(armour)?.max(0.0)),
                None => None,
            },
            burnt: damage.cause == Some(romevi_session::order::Cause::Fire),
        }),
        romevi_session::Order::Refused(refused) => Some(Order::Refused {
            target: id(refused.target)?,
            code: refused.code,
        }),
        _ => None,
    }
}

/// From the session thread: the server's orders of one turn, the player's ammunition among them.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    crate::combat::ammo::orders(received);
    markers::orders(received);
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in received.iter().filter_map(read) {
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

/// Queue a shot for the server; the local player's are recorded for telemetry.
pub(crate) fn report(report: Report) {
    if report.shooter.is_none() {
        telemetry::record(Record::Shot {
            weapon: report.weapon,
            origin: report.origin,
            direction: report.direction,
        });
    }
    if let Some(hit) = report.hit.filter(|_| report.shooter.is_none()) {
        let distance = (0..3)
            .map(|i| (hit.point[i] - report.origin[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        telemetry::record(Record::Hit {
            entity: target_entity(hit.target),
            weapon: report.weapon,
            bone: hit.bone,
            distance: distance.min(telemetry::MAX_DISTANCE),
        });
    }
    if let Ok(mut reports) = REPORTS.lock() {
        if reports.len() == KEPT {
            reports.pop_front();
        }
        reports.push_back(report);
    }
}

/// Whether shots wait to be sent.
pub(crate) fn waiting() -> bool {
    REPORTS.lock().is_ok_and(|reports| !reports.is_empty())
}

/// For the session thread: the shots to send, each stamped with `seen` of its target (the
/// server's time of what the game shows now of that target: a player is drawn at their own
/// delay; none for a shot that hit nothing).
pub(crate) fn reports(seen: impl Fn(Option<u64>) -> u32) -> Vec<ToServer> {
    REPORTS
        .lock()
        .map(|mut reports| reports.drain(..).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|report| ToServer::Shot {
            seen: seen(report.hit.map(|hit| hit.target)),
            weapon: report.weapon,
            origin: report.origin,
            direction: report.direction,
            hit: report.hit,
            shooter: report.shooter.map(|ped| ped.get()),
            pull: report.pull,
        })
        .collect()
}

/// A target as telemetry names it: a player, or a shared ped by its id.
fn target_entity(id: u64) -> Entity {
    match EntityId::new(id) {
        Some(ped) => Entity::Ped(ped.get()),
        None => Entity::Player(PlayerId::new(id)),
    }
}

/// The session ended: that server's orders and this game's reports to it are void.
pub(crate) fn clear() {
    crate::combat::ammo::clear();
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut reports) = REPORTS.lock() {
        reports.clear();
    }
    markers::clear();
    if let Ok(mut settle) = SETTLE.lock() {
        *settle = None;
    }
    if let Ok(mut hits) = STAND_IN_HITS.lock() {
        *hits = None;
    }
}

/// When a hit was last shown on each player's stand-in (the body poses hold back meanwhile).
pub(crate) fn stand_in_hits() -> BTreeMap<PlayerId, Instant> {
    STAND_IN_HITS
        .lock()
        .ok()
        .and_then(|hits| hits.clone())
        .unwrap_or_default()
}

fn entity_of(player: Option<PlayerId>) -> Entity {
    player.map_or(Entity::None, |id| target_entity(id.get()))
}

/// Carry the server's fight orders out; once a frame. `me` is this player's server id.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>) {
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    settle(game);
    markers::step();
    for order in batch {
        match order {
            Order::Refused { target, code } => refused(target, code),
            Order::Damage {
                target,
                attacker,
                weapon,
                damage,
                health,
                dead,
                bone,
                armour,
                burnt,
            } => damaged(
                game,
                me,
                &Dealt {
                    target,
                    attacker,
                    weapon,
                    damage,
                    health,
                    dead,
                    bone,
                    armour,
                    burnt,
                },
            ),
        }
    }
}

/// The fields of an [`Order::Damage`], for its steps.
#[derive(Clone, Copy)]
struct Dealt {
    target: PlayerId,
    attacker: Option<PlayerId>,
    weapon: u32,
    damage: f32,
    health: f32,
    dead: bool,
    bone: u32,
    armour: Option<f32>,
    burnt: bool,
}

/// The order `refused`: recorded.
fn refused(target: PlayerId, code: u32) {
    markers::refused(target, code);
    telemetry::record(Record::Decision {
        decision: telemetry::decision::HIT_REFUSED,
        entity: target_entity(target.get()),
        weapon: 0,
        value: 0.0,
        code,
    })
}

/// The order `damage`: let through by the hooks, applied to a shared ped, the local player or a
/// stand-in, and recorded.
fn damaged(game: &Game, me: Option<PlayerId>, dealt: &Dealt) {
    let Dealt {
        target,
        attacker,
        weapon,
        damage,
        dead,
        burnt,
        ..
    } = *dealt;
    crate::combat::hits::expect(game.image(), target, me);
    let killer = killer(attacker);
    if let Some(ped) = EntityId::new(target.get()) {
        // The game may mark a hit it is told this player dealt: once is enough, and that is below.
        romevi_game::hit_marker::unmarked(game.image(), || {
            shared_ped_damaged(game, me, ped, dealt, &killer);
        });
    } else if Some(target) == me {
        local_player_damaged(game, dealt, killer);
    } else {
        stand_in_damaged(game, me, dealt, &killer);
    }
    if attacker.is_some() && attacker == me && Some(target) != me && damage > 0.0 {
        markers::counted(game.image(), target, (dead, burnt));
    }
    telemetry::record(Record::Decision {
        decision: if dead {
            telemetry::decision::DEATH
        } else {
            telemetry::decision::DAMAGE
        },
        entity: target_entity(target.get()),
        weapon,
        value: damage,
        code: 0,
    });
}

/// The attacker's ped in this game (a shared ped's copy or a player's stand-in), as a native
/// argument; none: `null`.
fn killer(attacker: Option<PlayerId>) -> Value {
    attacker
        .and_then(|attacker| match EntityId::new(attacker.get()) {
            Some(ped) => crate::world::registry::ped(ped),
            None => crate::world::registry::stand_in(attacker),
        })
        .map_or(Value::Null, crate::game::entity)
}

/// A shared ped: its health and armour in this game's copy.
fn shared_ped_damaged(
    game: &Game,
    me: Option<PlayerId>,
    ped: EntityId,
    dealt: &Dealt,
    killer: &Value,
) {
    let Dealt {
        target,
        attacker,
        weapon,
        damage,
        health,
        dead,
        bone,
        armour,
        ..
    } = *dealt;
    crate::world::peds::damaged(game, ped, (health, armour), dead, killer);
    if attacker == me && damage > 0.0 {
        telemetry::record(Record::Damage {
            given: true,
            entity: target_entity(target.get()),
            weapon,
            bone,
            amount: damage,
            health_after: health,
            fatal: dead,
        });
    }
}

/// The local player: the hit shown, the server's health and armour after it (held a while), and
/// at 0 the death, in this game.
fn local_player_damaged(game: &Game, dealt: &Dealt, killer: Value) {
    let Dealt {
        attacker,
        weapon,
        damage,
        health,
        dead,
        bone,
        armour,
        ..
    } = *dealt;
    if let Some(ped) = game.ped() {
        let before = shown::health_of(game, &ped);
        let plan = shown::plan(before, health, dead, damage);
        let after = shown::show(game, &ped, plan, (bone, weapon), &killer);
        let armour = armour.map(shown::armour_argument);
        if let Some(armour) = armour {
            shown::set_armour(game, &ped, armour);
        }
        tracing::info!(
            "hit shown on this player: weapon {weapon:08X}, bone {bone:08X}, the game took {} \
             ({before:?} to {after:?}); health set to the server's {}{}",
            plan.hit
                .map_or_else(|| "nothing".to_owned(), |amount| amount.to_string()),
            plan.health,
            if dead { ", dead" } else { "" }
        );
        if dead && !shown::dying(game, &ped) {
            tracing::warn!(
                "the game does not show this player dying, and the server says they did"
            );
        }
        if !dead && shown::dying(game, &ped) {
            tracing::warn!(
                "the game shows this player dying after a hit the server says they survive"
            );
        }
        if let Ok(mut settle) = SETTLE.lock() {
            *settle = Settle::after(plan, dead, armour);
        }
    }
    if damage > 0.0 {
        telemetry::record(Record::Damage {
            given: false,
            entity: entity_of(attacker),
            weapon,
            bone,
            amount: damage,
            health_after: health,
            fatal: dead,
        });
    }
    if dead {
        telemetry::record(Record::Death {
            killer: entity_of(attacker),
            weapon,
            bone,
        });
    }
}

/// Once a frame after a hit: the local player's health back to the server's when the game took
/// more for that hit later, and their armour set to the server's.
fn settle(game: &Game) {
    let Ok(mut held) = SETTLE.lock() else {
        return;
    };
    let Some(settle) = held.as_mut() else {
        return;
    };
    let Some(ped) = game.ped() else {
        *held = None;
        return;
    };
    let frame = settle.step(shown::health_of(game, &ped));
    if let Some(health) = frame.health {
        tracing::info!("this player's health held at the server's {health} after a hit");
        shown::set_health(game, &ped, health, &Value::Null);
    }
    if let Some(armour) = frame.armour {
        shown::set_armour(game, &ped, armour);
    }
    if !frame.going {
        *held = None;
    }
}

/// Another player: the hit shown on their stand-in, which dies when the order says so.
fn stand_in_damaged(game: &Game, me: Option<PlayerId>, dealt: &Dealt, killer: &Value) {
    let Dealt {
        target,
        attacker,
        weapon,
        damage,
        health,
        dead,
        bone,
        ..
    } = *dealt;
    if damage > 0.0
        && let Some(guid) = crate::world::registry::stand_in(target)
    {
        let ped = crate::game::entity(guid);
        // A hit dealt by this player is shown with no one as its source: the hooks would take
        // the local player's damage to a stand-in for a new hit to report.
        let source = if attacker.is_some() && attacker == me {
            Value::Null
        } else {
            killer.clone()
        };
        let plan = shown::plan(shown::health_of(game, &ped), health, dead, damage);
        let after = shown::show_on_stand_in(game, &ped, plan, (bone, weapon), &source);
        // The flinch is the game's: the stand-in shows no pose of its player for a moment.
        if let Ok(mut hits) = STAND_IN_HITS.lock() {
            hits.get_or_insert_default().insert(target, Instant::now());
        }
        tracing::info!(
            "hit shown on the stand-in of player {}: weapon {weapon:08X}, bone {bone:08X}, \
             health {after:?} set to the server's {}",
            target.get(),
            plan.health
        );
    }
    if dead {
        crate::world::others::kill(game, target, killer);
    }
    if attacker == me && damage > 0.0 {
        telemetry::record(Record::Damage {
            given: true,
            entity: Entity::Player(target),
            weapon,
            bone,
            amount: damage,
            health_after: health,
            fatal: dead,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The order named `name` with the fields `args` holds, as the server's packet carries it.
    fn wire(name: &str, args: Vec<Value>) -> Option<romevi_session::Order> {
        let fields = args.into_iter().next()?;
        crate::world::order_from(name, fields)
    }

    /// The fight's order in `order`, read as the session thread reads it.
    fn read_wire(order: &Option<romevi_session::Order>) -> Option<Order> {
        order.as_ref().and_then(read)
    }

    #[test]
    fn the_server_s_fight_orders_are_read_and_anything_else_is_not() {
        let damage = wire(
            romevi_session::order::DAMAGE,
            vec![
                // `SKEL_Head`'s tag in this game.
                json!({"target": 2, "attacker": 1, "weapon": 7, "damage": 50.0,
                "health": 150.0, "dead": false, "bone": 0x34C5_3E77u32, "armour": 20.0}),
            ],
        );
        assert_eq!(
            read_wire(&damage),
            Some(Order::Damage {
                target: PlayerId::new(2),
                attacker: Some(PlayerId::new(1)),
                weapon: 7,
                damage: 50.0,
                health: 150.0,
                dead: false,
                bone: 0x34C5_3E77,
                armour: Some(20.0),
                burnt: false,
            })
        );
        // A death the player's own world caused names no attacker.
        let fell = wire(
            romevi_session::order::DAMAGE,
            vec![
                json!({"target": 2, "attacker": 0, "weapon": 0, "damage": 0.0,
                "health": 0.0, "dead": true, "bone": 0}),
            ],
        );
        assert!(matches!(
            read_wire(&fell),
            Some(Order::Damage {
                attacker: None,
                dead: true,
                armour: None,
                ..
            })
        ));
        let refused = wire(
            romevi_session::order::REFUSED,
            vec![json!({"target": 2, "code": 4})],
        );
        assert_eq!(
            read_wire(&refused),
            Some(Order::Refused {
                target: PlayerId::new(2),
                code: 4
            })
        );
        for bad in [
            wire(romevi_session::order::DAMAGE, vec![json!({"target": 2})]),
            wire(
                romevi_session::order::DAMAGE,
                vec![json!({"target": 0, "damage": 1.0, "health": 1.0, "dead": false})],
            ),
            wire("chat:message", vec![json!("hi")]),
        ] {
            assert_eq!(read_wire(&bad), None);
        }
    }

    #[test]
    fn reports_go_out_stamped_with_what_the_game_showed() {
        clear();
        report(Report {
            weapon: 7,
            origin: [0.0; 3],
            direction: [1.0, 0.0, 0.0],
            hit: Some(Hit {
                target: 2,
                point: [5.0, 0.0, 0.0],
                bone: 0,
            }),
            shooter: None,
            pull: 3,
        });
        // Stamped with the moment its target (player 2) is drawn at.
        let sent = reports(|target| if target == Some(2) { 1234 } else { 99 });
        assert!(matches!(
            sent.as_slice(),
            [ToServer::Shot {
                seen: 1234,
                weapon: 7,
                hit: Some(_),
                pull: 3,
                ..
            }]
        ));
        assert!(reports(|_| 1).is_empty());
    }
}

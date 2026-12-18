// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in's acts ([`super::acts`]) carried out in the game, and the weapon its player holds
//! put in its hand. Only a gun's shots are drawn, as bullets of that gun. Nothing a stand-in
//! does here hurts anyone: a drawn shot carries no damage and stops short of the local player,
//! a swing is shown only while the game hooks make a stand-in's blows harmless, and every hit is
//! the server's to show (`crate::combat::shown`).

use std::time::Instant;

use romevi_session::{Transform, action};
use serde_json::{Value, json};

use super::acts::{self, Act, Acting, DUCK_FOR};
use crate::game::arming::{self, Armed};
use crate::game::motion::vector;
use crate::game::native;
use crate::game::{Game, entity};

/// A swing reaches a target this near, in metres.
pub(super) const MELEE_REACH: f32 = 2.5;
/// `SHOOT_SINGLE_BULLET_BETWEEN_COORDS`'s damage for a drawn shot: none.
const DRAWN_DAMAGE: i64 = 0;
/// Its speed argument: the weapon's own.
const WEAPON_SPEED: f32 = -1.0;

/// This build's `TASK_MELEE` takes one pointer: its settings, 0x50 bytes, the attacker's entity
/// value (as natives take it, low half first) at 0 and the target's at 0x10, the rest 0.
#[repr(C, align(16))]
struct MeleeSettings {
    attacker: u128,
    target: u128,
    rest: [u64; MELEE_REST_CELLS],
}

/// The settings' eight-byte cells after the two entities: 0x50 bytes in all.
const MELEE_REST_CELLS: usize = 6;

/// What one frame shares among the stand-ins: weapon gives and shots not started yet, and
/// what a swing may reach (every live stand-in and the local player, with their places).
pub(super) struct Round {
    pub starts: usize,
    pub gives: usize,
    pub shots: usize,
    pub targets: Vec<(u128, [f32; 3])>,
    pub me: Option<[f32; 3]>,
}

/// A stand-in's acting this frame: its weapon, then what its player's flags start. Whether its
/// walk is held.
pub(super) fn act(
    game: &Game,
    who: (&str, u128),
    stand_in: (&mut Acting, &mut Armed),
    pose: &Transform,
    round: &mut Round,
    now: Instant,
) -> bool {
    let (name, guid) = who;
    let (acting, armed) = stand_in;
    let on_foot = !pose.action().has(action::IN_VEHICLE | action::DEAD);
    if let Some(weapon) = pose.combat().map(|combat| combat.weapon)
        && on_foot
    {
        hold_weapon(game, name, guid, weapon, armed, &mut round.gives);
    }
    let ped = entity(guid);
    let mut is_gun = |weapon: u32| super::guns::is_gun(game, weapon);
    for act in acts::decide(acting, pose, now, &mut round.shots, &mut is_gun) {
        perform(game, name, (guid, &ped), act, acting, pose, round);
    }
    acts::held(acting, pose, now)
}

/// Put its player's `weapon` in the stand-in's hand (given first), and say so once it is.
fn hold_weapon(
    game: &Game,
    name: &str,
    guid: u128,
    weapon: u32,
    armed: &mut Armed,
    gives: &mut usize,
) {
    let held = |armed: &Armed| matches!(armed, Armed::Done { weapon: done, ped } if *done == weapon && *ped == guid);
    let before = held(armed);
    arming::arm(game, guid, weapon, armed, gives);
    if !before && held(armed) {
        tracing::info!("{name}: weapon {weapon:08X} in hand");
    }
}

/// Carry one act out.
fn perform(
    game: &Game,
    name: &str,
    (guid, ped): (u128, &Value),
    act: Act,
    acting: &mut Acting,
    pose: &Transform,
    round: &Round,
) {
    match act {
        Act::Jump => {
            game.run(native!("TASK_JUMP"), &[ped.clone(), json!(false)]);
            tracing::info!("{name}: jumps");
        }
        Act::Climb => {
            game.run(native!("TASK_CLIMB"), &[ped.clone(), json!(true)]);
            tracing::info!("{name}: climbs");
        }
        Act::Reload { standing } => reload(game, name, ped, standing),
        Act::Swing => swing(game, name, guid, pose, round),
        Act::Shoot { aim, first } => {
            let drawn = shoot(game, ped, pose, aim, round.me);
            if first {
                tracing::info!(
                    "{name}: draws its player's shots{}",
                    if drawn {
                        ""
                    } else {
                        " (the first stopped short of this player)"
                    }
                );
            }
        }
        Act::Duck => {
            game.run(
                native!("TASK_DUCK"),
                &[ped.clone(), json!(DUCK_FOR.as_millis() as i64)],
            );
            tracing::info!("{name}: crouches");
        }
        Act::FallLimp => fall_limp(game, name, ped, acting),
        Act::GetUp => {
            // The gentle clearing: the immediate one may free a limp ped's ragdoll while the
            // game still uses it.
            game.run(
                native!("CLEAR_PED_TASKS"),
                &[ped.clone(), json!(false), json!(false)],
            );
            tracing::info!("{name}: gets up");
        }
    }
}

/// A reload: as a task when its player stands, of the weapon alone while it walks.
fn reload(game: &Game, name: &str, ped: &Value, standing: bool) {
    if standing {
        game.run(native!("TASK_RELOAD_WEAPON"), &[ped.clone(), json!(true)]);
    } else {
        game.run(native!("MAKE_PED_RELOAD"), std::slice::from_ref(ped));
    }
    tracing::info!(
        "{name}: reloads ({})",
        if standing { "standing" } else { "on the move" }
    );
}

/// Its player went down: its ped may ragdoll from now on (never switched off again, nor by a
/// player's bump), and is knocked down.
fn fall_limp(game: &Game, name: &str, ped: &Value, acting: &mut Acting) {
    if !acting.ragdoll_allowed {
        game.run(
            native!("SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT"),
            &[ped.clone(), json!(false)],
        );
        game.run(native!("SET_PED_CAN_RAGDOLL"), &[ped.clone(), json!(true)]);
        acting.ragdoll_allowed = true;
    }
    game.run(
        native!("TASK_KNOCKED_OUT"),
        &[ped.clone(), json!(0), json!(false)],
    );
    tracing::info!("{name}: falls limp");
}

/// A shot drawn from the stand-in toward its player's aim point: no damage, and short of the
/// local player at `me`. Whether one was drawn.
fn shoot(
    game: &Game,
    ped: &Value,
    pose: &Transform,
    aim: Option<[f32; 3]>,
    me: Option<[f32; 3]>,
) -> bool {
    let Some(weapon) = pose.combat().map(|combat| combat.weapon) else {
        return false;
    };
    let at = game
        .vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)])
        .unwrap_or(pose.position());
    let end = acts::shot_end(at, pose.heading(), aim);
    let from = acts::muzzle(at, pose.heading(), end);
    let Some(to) = acts::spare(from, end, me) else {
        return false;
    };
    game.run(
        native!("SHOOT_SINGLE_BULLET_BETWEEN_COORDS"),
        &[
            vector(from),
            vector(to),
            json!(DRAWN_DAMAGE),
            json!(true),
            json!(weapon),
            ped.clone(),
            json!(true),
            json!(WEAPON_SPEED),
            json!(false),
        ],
    )
}

/// A melee swing at the nearest target in reach: only while the game hooks keep a stand-in's
/// blows harmless (they would hurt here otherwise).
fn swing(game: &Game, name: &str, guid: u128, pose: &Transform, round: &Round) {
    if !(romevi_game::hooks::installed() && romevi_game::hooks::enabled()) {
        tracing::info!("{name}: its player swings; not shown, the game hooks are off");
        return;
    }
    let Some(target) = acts::nearest_within(pose.position(), guid, &round.targets, MELEE_REACH)
    else {
        tracing::info!("{name}: its player swings; no one is in reach");
        return;
    };
    let mut settings = MeleeSettings {
        attacker: guid,
        target,
        rest: [0; MELEE_REST_CELLS],
    };
    // SAFETY: the one cell is a pointer to `settings`, the framework's own 0x50 aligned bytes
    // (no script's number) that live through the call: what this build's `TASK_MELEE` reads.
    unsafe { game.raw(native!("TASK_MELEE"), &[(&raw mut settings) as u64]) };
    tracing::info!("{name}: swings at {target:032X}");
}

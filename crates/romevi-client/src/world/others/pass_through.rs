// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players this game's player passes through (`Order::PassThrough`, protocol 21): the
//! server says whom (every other player, or a list) whenever it changes and when the player is
//! spawned; each frame the player's ped and car and each such player's stand-in and car are
//! kept from touching (`SET_ENTITY_NO_COLLISION_ENTITY`, both ways, for this frame only, so
//! nothing is left behind when the order or a stand-in goes).
//!
//! The game keeps at most [`NO_COLLISION_LIST_MOST`] entities on one entity's no-collision list
//! (`+0x13B74FC`, `docs/design/NATIVES-TRACED.md`): two bodies a player (ped and car) leave
//! room for the [`PASS_THROUGH_PLAYERS`] nearest players, and further ones collide until they
//! come closer.

use std::sync::Mutex;

use romevi_session::order::PassThrough;
use romevi_session::{Order, PlayerId};
use serde_json::{Value, json};

use crate::game::{Game, native};
use crate::world::registry;

/// The most entities the game keeps on one entity's no-collision list: the bound its adder
/// checks (`+0x13B74FC`).
pub(crate) const NO_COLLISION_LIST_MOST: usize = 20;
/// The bodies of one player that pass through another's: their ped and their car.
pub(super) const BODIES_A_PLAYER: usize = 2;
/// The nearest players passed through each frame: as many as the player's ped's list holds
/// with each of them bringing [`BODIES_A_PLAYER`], less one, so a list the game itself added to
/// this frame still has room.
pub(crate) const PASS_THROUGH_PLAYERS: usize = NO_COLLISION_LIST_MOST / BODIES_A_PLAYER - 1;
/// `SET_ENTITY_NO_COLLISION_ENTITY`'s `thisFrameOnly`: the entry goes by itself after the frame.
const THIS_FRAME_ONLY: bool = true;
/// `GET_VEHICLE_PED_IS_USING`'s second argument, as the framework reads the player's car.
pub(super) const USING_ANY_SEAT: bool = false;

/// What the server said last; none until it says something.
static TOLD: Mutex<Option<PassThrough>> = Mutex::new(None);

/// From the session thread: the last pass-through order of a turn is kept.
pub(crate) fn orders(received: &[Order]) {
    let Some(last) = received.iter().rev().find_map(|order| match order {
        Order::PassThrough(told) => Some(told.clone()),
        _ => None,
    }) else {
        return;
    };
    tracing::info!(
        "pass through: every player {}, {} listed",
        last.everyone,
        last.players.len()
    );
    if let Ok(mut told) = TOLD.lock() {
        *told = Some(last);
    }
}

/// The session ended: the player collides with everyone again.
pub(crate) fn clear() {
    if let Ok(mut told) = TOLD.lock() {
        *told = None;
    }
}

/// The players of `others` (with where each is) this game passes through as `told` says: the
/// [`PASS_THROUGH_PLAYERS`] nearest to `at`.
pub(crate) fn chosen(
    told: &PassThrough,
    at: [f32; 3],
    others: Vec<(PlayerId, [f32; 3])>,
) -> Vec<PlayerId> {
    let mut listed: Vec<(f32, PlayerId)> = others
        .into_iter()
        .filter(|(player, _)| told.everyone || told.players.contains(&player.get()))
        .map(|(player, there)| (squared_distance(at, there), player))
        .collect();
    listed.sort_by(|one, other| one.0.total_cmp(&other.0));
    listed
        .into_iter()
        .take(PASS_THROUGH_PLAYERS)
        .map(|(_, player)| player)
        .collect()
}

fn squared_distance(one: [f32; 3], other: [f32; 3]) -> f32 {
    one.iter().zip(other).map(|(a, b)| (a - b) * (a - b)).sum()
}

/// A ped's body and the car it is in, as natives take them.
fn bodies(game: &Game, ped: Value) -> Vec<Value> {
    let car = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[ped.clone(), json!(USING_ANY_SEAT)],
    );
    std::iter::once(ped).chain(car).collect()
}

/// Once a frame, in the world: the player's ped and car kept from touching the chosen players'.
pub(crate) fn tick(game: &Game, in_world: bool, at: Option<[f32; 3]>) {
    let told = TOLD.lock().ok().and_then(|told| told.clone());
    let (Some(told), Some(at), true) = (told, at, in_world) else {
        return;
    };
    if !told.everyone && told.players.is_empty() {
        return;
    }
    let Some(ped) = game.ped() else {
        return;
    };
    let stand_ins: Vec<(PlayerId, u128)> =
        registry::read_in_place(Vec::new(), |copies| copies.stand_ins().collect());
    let others: Vec<(PlayerId, [f32; 3], Value)> = stand_ins
        .into_iter()
        .filter(|(_, guid)| game.valid(*guid))
        .filter_map(|(player, guid)| {
            let body = crate::game::entity(guid);
            let there = game.vector(native!("GET_ENTITY_COORDS"), &[body.clone(), json!(false)])?;
            Some((player, there, body))
        })
        .collect();
    let near = chosen(
        &told,
        at,
        others
            .iter()
            .map(|(player, there, _)| (*player, *there))
            .collect(),
    );
    let mine = bodies(game, ped);
    for (_, _, body) in others
        .into_iter()
        .filter(|(player, ..)| near.contains(player))
    {
        for theirs in bodies(game, body) {
            for own in &mine {
                pass(game, own, &theirs);
                pass(game, &theirs, own);
            }
        }
    }
}

/// `one` does not touch `other` this frame.
pub(super) fn pass(game: &Game, one: &Value, other: &Value) {
    game.run(
        native!("SET_ENTITY_NO_COLLISION_ENTITY"),
        &[one.clone(), other.clone(), json!(THIS_FRAME_ONLY)],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: u64) -> PlayerId {
        PlayerId::new(id)
    }

    #[test]
    fn the_players_listed_or_everyone_are_chosen_nearest_first_within_the_game_s_list() {
        let at = [0.0; 3];
        let listed = PassThrough {
            everyone: false,
            players: vec![2, 3],
        };
        let others = vec![
            (player(1), [1.0, 0.0, 0.0]),
            (player(2), [9.0, 0.0, 0.0]),
            (player(3), [4.0, 0.0, 0.0]),
        ];
        assert_eq!(chosen(&listed, at, others.clone()), [player(3), player(2)]);
        let everyone = PassThrough {
            everyone: true,
            players: Vec::new(),
        };
        assert_eq!(
            chosen(&everyone, at, others),
            [player(1), player(3), player(2)]
        );
        // More players than the game's list holds: the nearest.
        let crowd: Vec<(PlayerId, [f32; 3])> = (1..=20)
            .map(|id| (player(id), [id as f32, 0.0, 0.0]))
            .collect();
        let near = chosen(&everyone, at, crowd);
        assert_eq!(near.len(), PASS_THROUGH_PLAYERS);
        assert_eq!(near.first(), Some(&player(1)));
        // Each brings two bodies, and the player's own ped stays within the list.
        const { assert!(PASS_THROUGH_PLAYERS * BODIES_A_PLAYER < NO_COLLISION_LIST_MOST) };
    }

    #[test]
    fn the_last_order_of_a_turn_counts_and_a_new_session_forgets_it() {
        clear();
        let first = PassThrough {
            everyone: true,
            players: Vec::new(),
        };
        let second = PassThrough {
            everyone: false,
            players: vec![4],
        };
        orders(&[
            Order::PassThrough(first),
            Order::PassThrough(second.clone()),
        ]);
        assert_eq!(TOLD.lock().unwrap().clone(), Some(second));
        clear();
        assert_eq!(TOLD.lock().unwrap().clone(), None);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spawning a player: a resource names the place (`player:Spawn`), the player's game puts them
//! there and answers with the spawn's one-time token, and only then does the server show them.
//! The order goes to the game only once it is in free roam (the server's world): a game still in
//! its story would be moved on by the story, and its answer would not count.
use romevi_session::order::{Order, Spawn};
use romevi_session::{Error, Transform, resource::Event};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
/// To server resources, once the server shows the player (its game is told
/// `Order::SpawnTaken`).
pub(super) const PLAYER_SPAWNED: &str = "romevi:playerSpawned";

/// How long a game has to answer a spawn, from when it was sent.
pub(super) const PREPARE_TIME: Duration = Duration::from_secs(120);

/// The farthest a spawn may be from the middle of the map, on each axis.
const MAX_COORDINATE: f32 = 30_000.0;
/// The random bytes of a spawn's token.
const TOKEN_BYTES: usize = 16;

/// A spawn a game answered correctly: its token, and where it puts the player.
#[derive(Clone, Debug)]
pub(super) struct Prepared {
    token: String,
    pose: Transform,
}

impl Prepared {
    /// Where the spawn puts the player.
    pub fn pose(&self) -> Transform {
        self.pose
    }

    /// The spawn's one-time token.
    pub fn token(&self) -> &str {
        &self.token
    }
}

/// A player's spawn in waiting.
struct Pending {
    prepared: Prepared,
    /// The order, as the game gets it.
    order: Order,
    /// Set once the event went to the game: the game must answer before then.
    expires: Option<Instant>,
    /// The server took the game's answer: confirming it again repeats the outcome.
    taken: bool,
}

/// The spawns waiting for their games, one per player at most.
#[derive(Default)]
pub(super) struct Entries(BTreeMap<u64, Pending>);

/// Whether `position` and `heading` (radians) are a place in the world, and its pose.
pub(super) fn pose(position: [f32; 3], heading: f32) -> Option<Transform> {
    let on_map = position
        .iter()
        .all(|c| c.is_finite() && c.abs() <= MAX_COORDINATE);
    let turned = heading.is_finite() && heading.abs() <= std::f32::consts::TAU;
    if !on_map || !turned || !crate::world::motion::HEIGHT.contains(&position[2]) {
        return None;
    }
    Transform::new(position, heading).ok()
}

impl Entries {
    /// Forget player `id`'s spawn: its token is void from now on.
    pub fn remove(&mut self, id: u64) {
        self.0.remove(&id);
    }

    /// A new spawn at `spawn` for player `id`, replacing (and voiding) any earlier one. It
    /// waits for [`Entries::send`].
    pub fn prepare(&mut self, id: u64, spawn: Transform) -> Result<(), Error> {
        let mut random = [0u8; TOKEN_BYTES];
        getrandom::fill(&mut random).map_err(|_| Error::Resource)?;
        let token: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let [x, y, z] = spawn.position();
        let order = Order::Spawn(Spawn {
            x: f64::from(x),
            y: f64::from(y),
            z: f64::from(z),
            heading: f64::from(spawn.heading()),
            token: token.clone(),
        });
        self.0.insert(
            id,
            Pending {
                prepared: Prepared { token, pose: spawn },
                order,
                expires: None,
                taken: false,
            },
        );
        Ok(())
    }

    /// The order of player `id`'s waiting spawn, once: their game is in free roam now, and has
    /// [`PREPARE_TIME`] from now to answer.
    pub fn send(&mut self, id: u64, now: Instant) -> Option<Order> {
        let pending = self.0.get_mut(&id)?;
        if pending.expires.is_some() {
            return None;
        }
        pending.expires = Some(now + PREPARE_TIME);
        Some(pending.order.clone())
    }

    /// The spawn a game's answer with `token` answers for player `id` at `now`, if any.
    pub fn acknowledgement(&self, id: u64, token: &str, now: Instant) -> Option<Prepared> {
        let pending = self.0.get(&id)?;
        let expires = pending.expires?;
        if token != pending.prepared.token || !(pending.taken || now < expires) {
            return None;
        }
        Some(pending.prepared.clone())
    }

    /// The server took player `id`'s spawn `prepared`: `romevi:playerSpawned`, for the
    /// resources. None when it is not the spawn waiting.
    pub fn confirm(&mut self, id: u64, prepared: &Prepared) -> Option<Event> {
        let pending = self.0.get_mut(&id)?;
        if pending.prepared.token != prepared.token {
            return None;
        }
        pending.taken = true;
        Event::new(
            PLAYER_SPAWNED,
            vec![serde_json::Value::String(prepared.token.clone())],
        )
        .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(z: f32) -> Transform {
        pose([1.0, 2.0, z], 0.5).expect("a place on the map")
    }

    fn token(order: &Order) -> String {
        let Order::Spawn(spawn) = order else {
            panic!("a spawn: {order:?}");
        };
        spawn.token.clone()
    }

    #[test]
    fn a_spawn_far_from_the_game_s_own_world_is_a_place() {
        assert!(pose([29_000.0, -29_000.0, 50.0], 0.0).is_some());
        assert!(pose([30_000.5, 0.0, 50.0], 0.0).is_none());
    }

    #[test]
    fn a_sent_spawn_is_answered_by_its_token_for_its_player_in_time() {
        let mut entries = Entries::default();
        let now = Instant::now();
        entries.prepare(1, at(10.0)).unwrap();
        let order = entries.send(1, now).expect("sent");
        assert!(matches!(&order, Order::Spawn(spawn) if spawn.z == 10.0));
        let answer = token(&order);
        assert!(entries.acknowledgement(1, &answer, now).is_some());
        assert!(entries.acknowledgement(2, &answer, now).is_none());
        let wrong = "0".repeat(32);
        assert!(entries.acknowledgement(1, &wrong, now).is_none());
        assert!(
            entries
                .acknowledgement(1, &answer, now + PREPARE_TIME)
                .is_none()
        );
        // A second spawn voids the first token; after `remove` the new one is void too.
        entries.prepare(1, at(20.0)).unwrap();
        let second = entries.send(1, now).expect("sent");
        assert!(entries.acknowledgement(1, &answer, now).is_none());
        let again = token(&second);
        assert!(entries.acknowledgement(1, &again, now).is_some());
        entries.remove(1);
        assert!(entries.acknowledgement(1, &again, now).is_none());
    }

    #[test]
    fn a_spawn_is_sent_once_and_its_time_starts_when_sent() {
        let mut entries = Entries::default();
        let prepared_at = Instant::now();
        assert!(entries.send(9, prepared_at).is_none(), "nothing to send");
        entries.prepare(1, at(10.0)).unwrap();
        let waiting = entries.0[&1].order.clone();
        assert!(
            entries
                .acknowledgement(1, &token(&waiting), prepared_at)
                .is_none(),
            "not sent: not answered"
        );
        let later = prepared_at + 2 * PREPARE_TIME;
        let order = entries.send(1, later).expect("sent");
        assert_eq!(order, waiting, "the same arguments as prepared");
        assert!(entries.send(1, later).is_none(), "once");
        let answer = token(&order);
        assert!(
            entries
                .acknowledgement(1, &answer, later + PREPARE_TIME - Duration::from_secs(1))
                .is_some(),
            "the full time from sending"
        );
    }

    #[test]
    fn places_off_the_map_are_not_spawns() {
        assert!(pose([f32::NAN, 0.0, 0.0], 0.0).is_none());
        assert!(pose([40_000.0, 0.0, 0.0], 0.0).is_none());
        assert!(pose([0.0, 0.0, 0.0], 7.0).is_none());
        assert!(pose([0.0, 0.0, 0.0], 6.0).is_some());
    }

    #[test]
    fn a_confirmation_matches_the_answered_spawn_and_repeats() {
        let mut entries = Entries::default();
        let now = Instant::now();
        entries.prepare(1, at(10.0)).unwrap();
        let order = entries.send(1, now).unwrap();
        let prepared = entries
            .acknowledgement(1, &token(&order), now)
            .expect("answered");
        for _ in 0..2 {
            let spawned = entries.confirm(1, &prepared).expect("confirmed");
            assert_eq!(spawned.name, PLAYER_SPAWNED);
            assert_eq!(spawned.args, [serde_json::json!(token(&order))]);
        }
        assert!(entries.confirm(2, &prepared).is_none());
    }
}

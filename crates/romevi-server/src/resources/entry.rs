// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spawning a player: a resource names the place (`player:Spawn`), the player's game puts them
//! there and answers with the spawn's one-time token, and only then does the server show them.
//! The order goes to the game only once it is in free roam (the server's world): a game still in
//! its story would be moved on by the story, and its answer would not count.
use romevi_session::{Error, Transform, resource::Event};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Sent to the player's game: `{ x, y, z, heading }` and the token to answer with.
pub(super) const SPAWN: &str = "romevi:spawn";
/// The player's game answers with the token once it has put the player there.
pub(super) const SPAWNED: &str = "romevi:spawned";
/// To the player and to server resources, once the server shows the player.
pub(super) const PLAYER_SPAWNED: &str = "romevi:playerSpawned";

const PREPARE_TIME: Duration = Duration::from_secs(120);
#[derive(Clone, Debug)]
pub(super) struct Prepared {
    pub token: String,
    pub spawn: Transform,
}
struct Pending {
    prepared: Prepared,
    /// What the player's game is sent.
    event: Event,
    expires: Instant,
    /// Sent to the game (it is in free roam); until then it waits here.
    sent: bool,
    entered: bool,
}
#[derive(Default)]
pub(super) struct Entries(BTreeMap<u64, Pending>);

/// A place in the world: finite, on the map and between the ground limits.
pub(super) fn pose(position: [f32; 3], heading: f32) -> Option<Transform> {
    if position.iter().any(|n| !n.is_finite() || n.abs() > 30000.0)
        || !heading.is_finite()
        || heading.abs() > std::f32::consts::TAU
        || !crate::validate::HEIGHT.contains(&position[2])
    {
        return None;
    }
    Transform::new(position, heading).ok()
}
impl Entries {
    pub fn remove(&mut self, id: u64) {
        self.0.remove(&id);
    }
    /// A new spawn for `id`, replacing any earlier one. It waits until [`Entries::send`].
    pub fn prepare(&mut self, id: u64, spawn: Transform, now: Instant) -> Result<(), Error> {
        self.remove(id);
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| Error::Resource)?;
        let token = bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let [x, y, z] = spawn.position();
        let event = Event::new(
            SPAWN,
            vec![
                json!({"x":x,"y":y,"z":z,"heading":spawn.heading()}),
                json!(token),
            ],
        )?;
        self.0.insert(
            id,
            Pending {
                prepared: Prepared { token, spawn },
                event,
                expires: now + PREPARE_TIME,
                sent: false,
                entered: false,
            },
        );
        Ok(())
    }
    /// The event that orders `id`'s waiting spawn, once: their game is in free roam now. The
    /// game has `PREPARE_TIME` from now to answer.
    pub fn send(&mut self, id: u64, now: Instant) -> Option<Event> {
        let pending = self.0.get_mut(&id).filter(|pending| !pending.sent)?;
        pending.sent = true;
        pending.expires = now + PREPARE_TIME;
        Some(pending.event.clone())
    }
    pub fn acknowledgement(&self, id: u64, args: &[Value], now: Instant) -> Option<Prepared> {
        let pending = self.0.get(&id)?;
        if !pending.sent
            || args.len() != 1
            || args[0].as_str() != Some(pending.prepared.token.as_str())
            || (!pending.entered && now >= pending.expires)
        {
            return None;
        }
        Some(pending.prepared.clone())
    }
    pub fn confirm(&mut self, id: u64, prepared: &Prepared) -> Option<Event> {
        let pending = self.0.get_mut(&id)?;
        if pending.prepared.token != prepared.token {
            return None;
        }
        pending.entered = true;
        Some(Event {
            name: PLAYER_SPAWNED.into(),
            args: vec![json!(prepared.token)],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn here() -> Transform {
        pose([1.0, 2.0, 10.0], 0.0).unwrap()
    }
    fn token(event: &Event) -> Value {
        event.args[1].clone()
    }
    /// A spawn prepared and sent at once (the player is in free roam).
    fn order(entries: &mut Entries, id: u64, now: Instant) -> Event {
        entries.prepare(id, here(), now).unwrap();
        entries.send(id, now).unwrap()
    }
    #[test]
    fn stale_foreign_wrong_and_expired_answers_cannot_spawn() {
        let now = Instant::now();
        let mut entries = Entries::default();
        let event = order(&mut entries, 1, now);
        assert_eq!(event.name, SPAWN);
        assert_eq!(event.args[0]["z"], json!(10.0));
        let answer = vec![token(&event)];
        assert!(entries.acknowledgement(1, &answer, now).is_some());
        assert!(entries.acknowledgement(2, &answer, now).is_none());
        assert!(entries.acknowledgement(1, &[json!("0123")], now).is_none());
        assert!(
            entries
                .acknowledgement(1, &answer, now + PREPARE_TIME)
                .is_none()
        );
        let again = order(&mut entries, 1, now);
        assert!(entries.acknowledgement(1, &answer, now).is_none());
        let answer = vec![token(&again)];
        entries.remove(1);
        assert!(entries.acknowledgement(1, &answer, now).is_none());
    }
    #[test]
    fn a_spawn_waits_until_it_is_sent_and_is_sent_once() {
        let now = Instant::now();
        let mut entries = Entries::default();
        entries.prepare(1, here(), now).unwrap();
        // A token nobody was sent cannot be answered.
        let waiting = entries.0[&1].event.clone();
        assert!(
            entries
                .acknowledgement(1, &[token(&waiting)], now)
                .is_none()
        );
        // Sent long after it was ordered, the game still has its full time to answer.
        let later = now + PREPARE_TIME * 2;
        let event = entries.send(1, later).unwrap();
        assert_eq!(event.args, waiting.args);
        assert!(entries.send(1, later).is_none(), "sent once");
        assert!(
            entries
                .acknowledgement(1, &[token(&event)], later)
                .is_some()
        );
        assert!(entries.send(2, later).is_none());
    }
    #[test]
    fn places_off_the_map_are_not_spawns() {
        assert!(pose([f32::NAN, 0.0, 10.0], 0.0).is_none());
        assert!(pose([40000.0, 0.0, 10.0], 0.0).is_none());
        assert!(pose([0.0, 0.0, 10.0], 7.0).is_none());
    }
    #[test]
    fn confirmation_matches_the_prepared_spawn_and_is_repeatable() {
        let now = Instant::now();
        let mut entries = Entries::default();
        let event = order(&mut entries, 1, now);
        let answer = vec![token(&event)];
        let prepared = entries.acknowledgement(1, &answer, now).unwrap();
        assert_eq!(entries.confirm(1, &prepared).unwrap().args, answer);
        assert_eq!(entries.confirm(1, &prepared).unwrap().args, answer);
    }
}

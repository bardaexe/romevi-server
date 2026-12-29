// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a started resource puts players into the world. Without one a joining player waits under the
//! loading screen for a spawn that never comes (`frame/join_hold` in the game ends that wait), so
//! the owner is told as the server starts, and once more, by name, when a player really waits: a
//! resource that could spawn them may not do it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::Host;
use crate::resources::api::player::{SpawnState, spawn_state};
use crate::resources::catalog::Bundle;

/// The method that spawns a player, called on one or taken as a function.
const SPAWN: &str = "Spawn";
/// What a script's file is called.
const SCRIPT: &str = ".lua";
/// How long a player may be in the server's world without a spawn before the console says so.
const SPAWN_EXPECTED_WITHIN: Duration = Duration::from_secs(30);
/// What the owner does about it.
const HOW_TO_SPAWN: &str = "add \"spawnmanager\" to `start` under [resources] in server.toml (`romevi-server init` writes \
     that resource if it is not there), or start another one that calls `player:Spawn`";

/// The players who joined and whom nothing spawned yet, each with the time their wait began.
#[derive(Default)]
pub(super) struct Unspawned {
    since: BTreeMap<u64, Instant>,
    /// The console said it: once is enough.
    told: bool,
}

impl Unspawned {
    /// Player `id`'s game is in the server's world.
    pub(super) fn entered(&mut self, id: u64, now: Instant) {
        if !self.told {
            self.since.insert(id, now);
        }
    }

    /// A player who waited too long at `now`, once; `state` is how far a player's spawn is, none for
    /// one who left. While a resource holds a spawn, the wait does not count.
    fn overdue(&mut self, now: Instant, state: impl Fn(u64) -> Option<SpawnState>) -> Option<u64> {
        self.since.retain(|id, since| match state(*id) {
            Some(SpawnState::None) => true,
            Some(SpawnState::Held) => {
                *since = now;
                true
            }
            Some(SpawnState::Ordered | SpawnState::Spawned) | None => false,
        });
        let late = |since: &Instant| now.duration_since(*since) >= SPAWN_EXPECTED_WITHIN;
        let (id, _) = self.since.iter().find(|(_, since)| late(since))?;
        let id = *id;
        self.told = true;
        self.since.clear();
        Some(id)
    }
}

/// Whether `script` calls a method named [`SPAWN`]: read from its text, which is right for every way
/// scripts write it but one that builds the name.
fn spawns(script: &str) -> bool {
    script.match_indices(SPAWN).any(|(at, _)| {
        let called = script[..at].ends_with([':', '.']);
        let whole = !script[at + SPAWN.len()..]
            .starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_');
        called && whole
    })
}

fn spawns_players(bundle: &Bundle) -> bool {
    let mut scripts = (bundle.scripts.files.iter()).filter(|(path, _)| path.ends_with(SCRIPT));
    scripts.any(|(_, text)| spawns(&String::from_utf8_lossy(text)))
}

impl Host {
    /// Whether one of the started resources spawns players.
    pub(super) fn has_a_spawner(&self) -> bool {
        self.bundles.iter().any(spawns_players)
    }

    /// Tell the owner, as the server starts, when nobody would be put into the world.
    pub(super) fn warn_without_spawns(&self) {
        if !self.has_a_spawner() {
            warn!(
                "resource",
                "no started resource spawns players (none calls `player:Spawn`), so nobody who joins is put into \
                 the world: {HOW_TO_SPAWN}"
            );
        }
    }

    /// Tell the owner, once, of a player nothing spawned.
    pub fn unspawned_maintain(&mut self, now: Instant) {
        if let Some(id) = self.unspawned_too_long(now) {
            warn!(
                "resource",
                "{} · #{id} joined {} seconds ago and no resource has spawned them: {HOW_TO_SPAWN}",
                self.name(id),
                SPAWN_EXPECTED_WITHIN.as_secs()
            );
        }
    }

    /// A player nothing spawned for too long, the first time there is one.
    fn unspawned_too_long(&mut self, now: Instant) -> Option<u64> {
        let (book, in_world) = (&self.book, &self.in_world);
        self.unspawned.overdue(now, |id| {
            in_world.contains(&id).then(|| spawn_state(book, id))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::tests::{Fixture, player};

    #[test]
    fn a_script_s_spawn_is_told_from_what_only_sounds_like_it() {
        for calls in [
            "player:Spawn(Vector3(1.0, 2.0, 3.0))",
            "Player.OnJoining(function(p) p:Spawn (home) end)",
            "local put = player.Spawn",
        ] {
            assert!(spawns(calls), "{calls}");
        }
        for other in [
            "Player.OnSpawned(greet)",
            "player:SpawnCar()",
            "Spawn(1)",
            "",
        ] {
            assert!(!spawns(other), "{other}");
        }
    }

    #[test]
    fn a_server_whose_resources_spawn_nobody_is_known_as_it_starts() {
        let fixture = Fixture::new();
        fixture.resource("quiet", "scripts = ['server.lua']", "print('here')");
        let spawns = "Player.OnJoining(function(p) p:Spawn(Vector3(1.0, 2.0, 10.0)) end)";
        fixture.resource("spawner", "scripts = ['server.lua']", spawns);
        assert!(!fixture.host(&[]).has_a_spawner());
        assert!(!fixture.host(&["quiet"]).has_a_spawner());
        assert!(fixture.host(&["quiet", "spawner"]).has_a_spawner());
    }

    #[test]
    fn a_player_nothing_spawns_is_told_of_once() {
        let fixture = Fixture::new();
        fixture.resource("quiet", "scripts = ['server.lua']", "print('here')");
        let mut host = fixture.host(&["quiet"]);
        host.players(vec![player(1), player(2)]);
        host.in_world(1, true);
        let start = Instant::now();
        assert_eq!(host.unspawned_too_long(start), None);
        let later = start + SPAWN_EXPECTED_WITHIN;
        assert_eq!(host.unspawned_too_long(later), Some(1));
        host.in_world(2, true);
        let much_later = later + SPAWN_EXPECTED_WITHIN * 2;
        assert_eq!(host.unspawned_too_long(much_later), None, "said once");
    }

    #[test]
    fn a_player_spawned_held_or_gone_is_not_waited_for() {
        let mut waiting = Unspawned::default();
        let start = Instant::now();
        let later = start + SPAWN_EXPECTED_WITHIN;
        for id in 1..=4 {
            waiting.entered(id, start);
        }
        let state = |id| match id {
            1 => Some(SpawnState::Ordered),
            2 => Some(SpawnState::Spawned),
            3 => Some(SpawnState::Held),
            _ => None,
        };
        assert_eq!(waiting.overdue(later, state), None);
        // The one held is let go and never spawned: their wait begins then.
        let let_go = |_| Some(SpawnState::None);
        assert_eq!(waiting.overdue(later, let_go), None);
        assert_eq!(
            waiting.overdue(later + SPAWN_EXPECTED_WITHIN, let_go),
            Some(3)
        );
    }
}

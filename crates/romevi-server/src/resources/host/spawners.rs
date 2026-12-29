// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a started resource puts players into the world. Without one a joining player waits under the
//! loading screen for a spawn that never comes (`frame/join_hold` in the game ends that wait), so
//! the owner is told as the server starts.

use super::Host;
use crate::resources::catalog::Bundle;

/// The method that spawns a player, called on one or taken as a function.
const SPAWN: &str = "Spawn";
/// What a script's file is called.
const SCRIPT: &str = ".lua";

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
                "no started resource spawns players (none calls `player:Spawn`): who joins waits under \
                 the loading screen for a while, then stands in the world unseen by the others. Start a \
                 resource that spawns players"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::tests::Fixture;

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
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The presence resources set, per player.

use crate::resources::tests::{Fixture, player};

#[test]
fn the_presence_resources_set_is_handed_to_the_leases_per_player() {
    let fixture = Fixture::new();
    fixture.resource(
        "presence",
        "scripts = ['server.lua']",
        r#"
        Discord.SetDefaultPresence({ state = "In the city" })
        Player.OnJoining(function(player)
            Discord.SetPresence(player, { details = "Just arrived" })
        end)
        "#,
    );
    let mut host = fixture.host(&["presence"]);
    host.players(vec![player(1), player(2)]);
    host.outgoing();
    let presence = host.presence();
    assert_eq!(
        presence.get(&1),
        Some(&serde_json::json!({ "details": "Just arrived", "state": "In the city" }))
    );
    assert_eq!(presence.len(), 2);
    // A player who left is no longer handed anything; one who stays keeps theirs.
    host.players(vec![player(1)]);
    host.outgoing();
    assert_eq!(host.presence().keys().copied().collect::<Vec<_>>(), [1]);
    // The resource stopped: nothing is left.
    host.console("stop presence").unwrap();
    host.outgoing();
    assert!(host.presence().is_empty());
}

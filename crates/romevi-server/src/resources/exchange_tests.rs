// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's step against the world's lock: what scripts ask for is carried out
//! without the lock held, so a call that takes it itself never waits on its own thread.

use super::exchange::{PlayerList, Seen, apply};
use super::host::Host;
use super::tests::Fixture;
use crate::{Server, ServerOptions};

/// A server on loopback, not serving: the step runs on the test's thread.
fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A script's profile call is carried out by the service's step, which reads the player's seat
/// under the world's lock. The step once ran the scripts' calls while it held that lock itself:
/// the resource thread waited on itself, and every thread that needed the world after it, which
/// froze the whole server. Here the second take fails the test at once instead (`Hub::world`).
#[test]
fn a_profile_call_is_carried_out_without_the_world_lock_held() {
    let fixture = Fixture::new();
    fixture.resource(
        "profiles",
        "script 'server.lua'",
        "Command.Register('ask', function(_, args)
            Player.Get(tonumber(args[1])):GetProfile('username')
        end)",
    );
    let server = server();
    let hub = &server.shared;
    let (member, _) = hub
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    hub.request(&member, "LOADED 0 free-roam").unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["profiles".into()],
        Some(std::sync::Arc::downgrade(hub)),
    )
    .unwrap();
    let mut list = PlayerList::default();
    hub.world(|lobby| Seen::read(hub, lobby, &mut list))
        .tell(&mut host);
    let id = member.id.get();
    host.console(&format!("ask {id}")).unwrap();
    apply(hub, &mut host);
    // An offline server answers every profile call at once, everything refused.
    let answered = hub.profiles.take_done();
    assert_eq!(answered.len(), 1, "the call reached the portal's queue");
    assert_eq!(answered[0].player, id);
}

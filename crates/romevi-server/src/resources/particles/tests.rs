// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `ParticleEffect` through the resource host: what a script plays and starts reaches a game
//! whose push stream is open, changes and stops follow, and a stopped resource's loops fade out.

use crate::resources::host::{Host, Outgoing};
use crate::resources::push_queue::{PushReceiver, channel};
use crate::resources::tests::{Fixture, player, seen_named};
use romevi_session::Order;
use romevi_session::packet::{self, ToClient};
use serde_json::json;

/// A host running `server` as resource `fx`, with player 1 joined (near the map's middle) and
/// listening.
fn effects(fixture: &Fixture, server: &str) -> (Host, PushReceiver) {
    fixture.resource("fx", "scripts = ['server.lua']", server);
    let mut host = fixture.host(&["fx"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1)]);
    host.outgoing();
    let (to, packets) = channel();
    host.connection(1, 1);
    host.listen(1, 1, to);
    (host, packets)
}

/// The orders player 1's game was handed since the last call.
fn orders(host: &mut Host, packets: &PushReceiver) -> Vec<Order> {
    host.outgoing();
    host.flush();
    let mut found = Vec::new();
    while let Ok(out) = packets.try_recv() {
        let Outgoing::Packets(bytes) = out else {
            continue;
        };
        for line in packet::lines(&bytes) {
            if let Ok(ToClient::Order(order)) = ToClient::decode(line) {
                found.push(order);
            }
        }
    }
    found
}

/// Player 1 runs a command.
fn run(host: &mut Host, line: &str) {
    host.player_command(1, &format!("/{line}"));
    host.outgoing();
    host.outgoing();
}

#[test]
fn a_loop_reaches_a_game_that_opens_later_and_changes_and_stops_follow() {
    let fixture = Fixture::new();
    let (mut host, packets) = effects(
        &fixture,
        "local fire = ParticleEffect.Create('my_asset', 'my_effect', Vector3(5.0, 6.0, 7.0), { scale = 2.0, tint = { r = 255, g = 0, b = 0 } }) \
         seen('made', fire.Id, fire:GetScale(), fire:GetTint().r, #ParticleEffect.All()) \
         Command.Register('dim', function() seen('dimmed', fire:SetAlpha(0.25), fire:GetAlpha()) end) \
         Command.Register('end', function() seen('ended', fire:Stop(), fire:Exists(), fire:Stop()) end) \
         Command.Register('burst', function() seen('burst', ParticleEffect.Play('my_asset', 'my_effect', Vector3(1.0, 1.0, 10.0))) end)",
    );
    let made = seen_named(&mut host);
    assert_eq!(made[0].0, "made");
    assert_eq!(made[0].1[1..], [json!(2.0), json!(255), json!(1)]);
    // Started before the game's push stream opened: given when it opened.
    let given = orders(&mut host, &packets);
    let Some(Order::ParticlesPut(put)) = given.iter().find(|o| matches!(o, Order::ParticlesPut(_)))
    else {
        panic!("no effect was given: {given:?}");
    };
    assert_eq!(put.effects[0].asset, romevi_natives::joaat("my_asset"));
    assert_eq!(put.effects[0].name, romevi_natives::joaat("my_effect"));
    assert_eq!(put.effects[0].look.tint, Some([1.0, 0.0, 0.0]));
    run(&mut host, "dim");
    assert_eq!(
        seen_named(&mut host),
        [("dimmed".to_owned(), vec![json!(true), json!(0.25)])]
    );
    assert!(
        orders(&mut host, &packets)
            .iter()
            .any(|o| matches!(o, Order::ParticlesPut(_)))
    );
    run(&mut host, "burst");
    assert_eq!(
        seen_named(&mut host),
        [("burst".to_owned(), vec![json!(1)])]
    );
    assert!(
        orders(&mut host, &packets)
            .iter()
            .any(|o| matches!(o, Order::ParticlePlay(_)))
    );
    run(&mut host, "end");
    assert_eq!(
        seen_named(&mut host),
        [(
            "ended".to_owned(),
            vec![json!(true), json!(false), json!(false)]
        )]
    );
    let stopped = orders(&mut host, &packets);
    assert!(
        stopped
            .iter()
            .any(|o| matches!(o, Order::ParticlesStop(stop) if !stop.at_once)),
        "{stopped:?}"
    );
}

#[test]
fn a_stopped_resource_s_loops_fade_and_bad_asks_raise() {
    let fixture = Fixture::new();
    let (mut host, packets) = effects(
        &fixture,
        "ParticleEffect.Create('my_asset', 'my_effect', Vector3(5.0, 6.0, 7.0)) \
         local long = string.rep('x', 65) \
         seen('long', pcall(ParticleEffect.Create, long, 'my_effect', Vector3(5.0, 6.0, 7.0))) \
         seen('scale', pcall(ParticleEffect.Play, 'a', 'b', Vector3(5.0, 6.0, 7.0), { scale = 20 })) \
         seen('offset', pcall(ParticleEffect.Create, 'a', 'b', Vector3(5.0, 6.0, 7.0), { offset = Vector3(1, 1, 1) }))",
    );
    for (name, values) in seen_named(&mut host) {
        assert_eq!(values[0], json!(false), "{name} should raise: {values:?}");
    }
    orders(&mut host, &packets);
    host.console("stop fx").unwrap();
    let given = orders(&mut host, &packets);
    assert!(
        given.iter().any(
            |o| matches!(o, Order::ParticlesStop(stop) if !stop.at_once && stop.ids.len() == 1)
        ),
        "{given:?}"
    );
}

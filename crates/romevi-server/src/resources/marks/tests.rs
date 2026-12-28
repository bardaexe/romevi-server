// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Blip` and `Marker` through the resource host: what a script makes reaches a game whose push
//! stream is open, who is inside a marker reaches its hooks, and a stopped resource's marks go.

use crate::resources::host::{Host, Outgoing};
use crate::resources::tests::{Fixture, player, seen_named};
use romevi_session::Order;
use romevi_session::packet::{self, ToClient};
use serde_json::json;
use std::time::{Duration, Instant};

/// A host running `server` as resource `map`, with player 1 joined, spawned and listening.
fn map(fixture: &Fixture, server: &str) -> (Host, crate::resources::push_queue::PushReceiver) {
    fixture.resource("map", "scripts = ['server.lua']", server);
    let mut host = fixture.host(&["map"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1)]);
    crate::resources::api::player::spawned(&host.book, 1);
    host.outgoing();
    let (to, packets) = crate::resources::push_queue::channel();
    host.connection(1, 1);
    host.listen(1, 1, to);
    (host, packets)
}

/// The orders player 1's game was handed since the last call.
fn orders(host: &mut Host, packets: &crate::resources::push_queue::PushReceiver) -> Vec<Order> {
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
fn a_blip_and_a_marker_reach_the_game_and_changes_follow() {
    let fixture = Fixture::new();
    let (mut host, packets) = map(
        &fixture,
        "local shop = Blip.Create(Vector3(5.0, 6.0, 7.0), { sprite = 'blip_ambient_atm', scale = 1.5 }) \
         local ring = Marker.Create(Vector3(1.0, 2.0, 3.0), { shape = 'chevron', colour = 'red', radius = 2.0 }) \
         seen('made', shop.Id, ring.Id, shop:GetScale(), ring:GetColour(), ring:GetShape(), #Blip.All()) \
         Command.Register('grow', function() seen('grown', shop:SetScale(3.0), shop:GetScale()) end) \
         Command.Register('drop', function() seen('dropped', shop:Delete(), shop:Exists(), Blip.Get(shop.Id) == nil) end)",
    );
    let made = seen_named(&mut host);
    assert_eq!(made[0].0, "made");
    assert_eq!(
        made[0].1[2..],
        [json!(1.5), json!("red"), json!("chevron"), json!(1)]
    );
    let given = orders(&mut host, &packets);
    let Some(Order::BlipPut(put)) = given.iter().find(|o| matches!(o, Order::BlipPut(_))) else {
        panic!("no blip was given: {given:?}");
    };
    assert_eq!(put.resource, "map");
    assert_eq!(put.blips[0].position, [5.0, 6.0, 7.0]);
    assert_eq!(
        put.blips[0].sprite,
        Some(romevi_natives::joaat("blip_ambient_atm"))
    );
    let Some(Order::MarkerPut(put)) = given.iter().find(|o| matches!(o, Order::MarkerPut(_)))
    else {
        panic!("no marker was given: {given:?}");
    };
    assert_eq!(put.markers[0].colour, romevi_natives::joaat("color_red"));
    assert_eq!(put.markers[0].radius, 2.0);
    run(&mut host, "grow");
    assert_eq!(
        seen_named(&mut host),
        [("grown".to_owned(), vec![json!(true), json!(3.0)])]
    );
    let given = orders(&mut host, &packets);
    assert!(
        matches!(given.as_slice(), [Order::BlipPut(put)] if put.blips[0].scale == 3.0),
        "{given:?}"
    );
    run(&mut host, "drop");
    assert_eq!(
        seen_named(&mut host),
        [(
            "dropped".to_owned(),
            vec![json!(true), json!(false), json!(true)]
        )]
    );
    let given = orders(&mut host, &packets);
    assert!(
        matches!(given.as_slice(), [Order::BlipDrop(gone)] if gone.ids.len() == 1),
        "{given:?}"
    );
    host.stop_all();
}

#[test]
fn a_player_inside_a_marker_is_heard_and_a_stopped_resource_s_marks_go() {
    let fixture = Fixture::new();
    // Player 1 stands at (0, 0, 10).
    let (mut host, packets) = map(
        &fixture,
        "local ring = Marker.Create(Vector3(0.5, 0.0, 9.5), { radius = 1.5, height = 2.0 }) \
         Marker.OnEntered(function(marker, player) seen('entered', marker == ring, player.Id, #marker:GetPlayers()) end) \
         Marker.OnLeft(function(marker, player) seen('left', marker == ring, player.Id) end) \
         Command.Register('away', function() ring:SetPosition(Vector3(50.0, 0.0, 9.5)) end)",
    );
    orders(&mut host, &packets);
    let now = Instant::now();
    host.marks_maintain(now);
    host.outgoing();
    assert_eq!(
        seen_named(&mut host),
        [("entered".to_owned(), vec![json!(true), json!(1), json!(1)])]
    );
    run(&mut host, "away");
    host.marks_maintain(now + Duration::from_secs(1));
    host.outgoing();
    assert_eq!(
        seen_named(&mut host),
        [("left".to_owned(), vec![json!(true), json!(1)])]
    );
    orders(&mut host, &packets);
    host.console("stop map").unwrap();
    let given = orders(&mut host, &packets);
    assert!(
        given.iter().any(
            |o| matches!(o, Order::MarksClear(clear) if clear.resource.as_deref() == Some("map"))
        ),
        "{given:?}"
    );
}

#[test]
fn a_blip_s_label_and_colour_are_kept_changed_and_checked() {
    let fixture = Fixture::new();
    let (mut host, packets) = map(
        &fixture,
        "local bank = Blip.Create(Vector3(5.0, 6.0, 7.0), { label = 'Bank', colour = 'white' }) \
         seen('made', bank:GetLabel(), bank:GetColour()) \
         Command.Register('rob', function() \
             seen('robbed', bank:SetColour('red'), bank:GetColour(), bank:SetLabel(nil), bank:GetLabel() == nil) \
         end) \
         Command.Register('wrong', function() \
             seen('wrong', pcall(bank.SetColour, bank, 'pink'), pcall(bank.SetLabel, bank, ''), \
                 pcall(Blip.Create, Vector3(0.0, 0.0, 0.0), { colour = 'teal' })) \
         end)",
    );
    assert_eq!(
        seen_named(&mut host),
        [("made".to_owned(), vec![json!("Bank"), json!("white")])]
    );
    let given = orders(&mut host, &packets);
    let Some(Order::BlipPut(put)) = given.iter().find(|o| matches!(o, Order::BlipPut(_))) else {
        panic!("no blip was given: {given:?}");
    };
    assert_eq!(put.blips[0].label.as_deref(), Some("Bank"));
    assert_eq!(
        put.blips[0].colour,
        Some(romevi_natives::joaat("color_white"))
    );
    run(&mut host, "rob");
    assert_eq!(
        seen_named(&mut host),
        [(
            "robbed".to_owned(),
            vec![json!(true), json!("red"), json!(true), json!(true)]
        )]
    );
    let given = orders(&mut host, &packets);
    assert!(
        given.iter().any(|o| matches!(o, Order::BlipPut(put)
            if put.blips[0].colour == Some(romevi_natives::joaat("color_red"))
                && put.blips[0].label.is_none())),
        "{given:?}"
    );
    run(&mut host, "wrong");
    let wrong = seen_named(&mut host);
    assert_eq!(wrong[0].0, "wrong");
    // Each of the three raised: pcall's first result is false.
    let failed: Vec<&serde_json::Value> = wrong[0]
        .1
        .iter()
        .filter(|value| **value == json!(false))
        .collect();
    assert_eq!(failed.len(), 3, "{wrong:?}");
    host.stop_all();
}

#[test]
fn a_blip_s_unset_sprite_radius_audience_and_bucket_read_nil() {
    let fixture = Fixture::new();
    let (mut host, _packets) = map(
        &fixture,
        "local bank = Blip.Create(Vector3(5.0, 6.0, 7.0), { bucket = 2 }) \
         seen('made', bank:GetSprite() == nil, bank:GetRadius() == nil, \
             bank:GetVisibleTo() == nil, bank:GetBucket()) \
         Command.Register('open', function() \
             bank:SetVisibleTo({ Player.Get(1) }) \
             seen('opened', #bank:GetVisibleTo(), bank:SetVisibleTo(nil), \
                 bank:GetVisibleTo() == nil, bank:SetBucket(nil), bank:GetBucket() == nil) \
         end)",
    );
    assert_eq!(
        seen_named(&mut host),
        [(
            "made".to_owned(),
            vec![json!(true), json!(true), json!(true), json!(2)]
        )]
    );
    run(&mut host, "open");
    assert_eq!(
        seen_named(&mut host),
        [(
            "opened".to_owned(),
            vec![json!(1), json!(true), json!(true), json!(true), json!(true)]
        )]
    );
    host.stop_all();
}

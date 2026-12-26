// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetUnlock`, `IsUnlocked` and `GetUnlocks` as resources use them (the fixture in
//! `tests.rs`), and what the player's push stream sends of them.
use super::tests::{Fixture, player, run, seen, turn};
use crate::app::{Seat, SeatLink};
use crate::resources::Outgoing;
use crate::resources::push_queue::{self, PushReceiver};
use romevi_natives::joaat;
use romevi_session::PlayerId;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

const LIVERY: &str = "vehiclemod_akane_livery_lyr2_dualstripes1";
const SCRIPT: &str = r#"
    local LIVERY = 'vehiclemod_akane_livery_lyr2_dualstripes1'
    local values = { on = true, off = false }
    Command.Register('unlock', function(_, args)
        seen(Player.Get(tonumber(args[1])):SetUnlock(args[2] or LIVERY, values[args[3]]))
    end)
    Command.Register('is', function(_, args)
        seen(Player.Get(tonumber(args[1])):IsUnlocked(args[2] or LIVERY))
    end)
    Command.Register('list', function(_, args)
        local rules = Player.Get(tonumber(args[1])):GetUnlocks()
        seen(rules[Hash.Of(LIVERY)], next(rules) ~= nil)
    end)
    Command.Register('kind', function()
        seen(Player.Get(1):SetGameSystem('unlock_vehicle_liveries', false))
    end)
    Command.Register('mistakes', function()
        local player = Player.Get(1)
        local _, empty = pcall(player.SetUnlock, player, '', true)
        local _, wrong = pcall(player.SetUnlock, player, LIVERY, 'yes')
        local _, item = pcall(player.IsUnlocked, player, 1.5)
        seen(tostring(empty), tostring(wrong), tostring(item))
    end)
"#;

/// A server with seats for players 1 and 2, and each one's push stream.
fn server() -> (crate::Server, [PushReceiver; 2]) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let streams = [1, 2].map(|number| {
        let id = PlayerId::new(number);
        server.shared.world(|lobby| {
            let link = SeatLink::new(format!("token-{number}"), None);
            let connection = lobby.connect();
            lobby
                .seats
                .insert(id, Seat::new(link, connection, Instant::now()));
        });
        let (send, pushed) = push_queue::channel();
        let mut streams = server.shared.streams.lock().unwrap();
        streams.insert(id, (number, send));
        pushed
    });
    (server, streams)
}

#[test]
fn a_rule_is_one_player_s_and_beats_the_kind_s_switch() {
    let (server, [first, second]) = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let mut ask = |line: &str| -> Vec<Value> {
        run(&mut host, line);
        seen(&mut host).remove(0)
    };
    // The kind is on by default: open without a rule.
    assert_eq!(ask("is 1"), [json!(true)]);
    assert_eq!(ask(&format!("unlock 1 {LIVERY} off")), [json!(true)]);
    assert_eq!(ask("is 1"), [json!(false)]);
    assert_eq!(ask("is 2"), [json!(true)]);
    assert_eq!(ask("list 1"), [json!(false), json!(true)]);
    assert_eq!(ask("list 2"), [json!(null), json!(false)]);
    assert!(matches!(first.try_recv(), Ok(Outgoing::Unlocks)));
    assert!(first.try_recv().is_err() && second.try_recv().is_err());
    // Open for them alone while the kind is off.
    assert_eq!(ask("kind"), [json!(true)]);
    assert_eq!(ask(&format!("unlock 1 {LIVERY} on")), [json!(true)]);
    assert_eq!(ask("is 1"), [json!(true)]);
    // Taken back: the kind's switch.
    assert_eq!(ask(&format!("unlock 1 {LIVERY}")), [json!(true)]);
    assert_eq!(ask("is 1"), [json!(false)]);
    // What is no item of a known kind takes no rule and is never unlocked here.
    assert_eq!(
        ask("unlock 1 unlock_gtaplus on"),
        [json!(false), json!("unknown-item")]
    );
    assert_eq!(ask("is 1 unlock_gtaplus"), [json!(false)]);
}

#[test]
fn a_stopped_resource_s_rules_go_and_mistakes_raise() {
    let (server, [stream, _second]) = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "mistakes");
    let mistakes = seen(&mut host).remove(0);
    for (index, said) in [
        "argument 1 (item) must not be empty",
        "argument 2 (unlocked) must be a boolean",
        "argument 1 (item) must be a",
    ]
    .into_iter()
    .enumerate()
    {
        let text = mistakes[index].as_str().unwrap();
        assert!(text.contains(said), "{text}");
    }
    run(&mut host, &format!("unlock 1 {LIVERY} off"));
    let hub = &server.shared;
    let rule = || hub.world(|world| world.item_rules.of(PlayerId::new(1), joaat(LIVERY)));
    assert_eq!(rule(), Some(false));
    host.stop_all();
    assert_eq!(rule(), None);
    let asked = stream.try_iter();
    assert_eq!(
        asked
            .filter(|asked| matches!(asked, Outgoing::Unlocks))
            .count(),
        2,
        "once for the rule, once for its end"
    );
}

/// What the player's push stream writes: nothing without a rule, one order for many changes,
/// nothing again while nothing changed, and the empty lists when the last rule went.
#[test]
fn the_push_stream_sends_the_newest_rules_once() {
    use romevi_session::packet::ToClient;
    use romevi_session::{Order, Wire, order::Unlocks};
    let (server, _streams) = server();
    let hub = &server.shared;
    let id = PlayerId::new(1);
    let rim = "vehiclemod_rim_donk_001";
    let set = |item: &str, open| {
        hub.decide(|world| world.set_unlock("shop", id, joaat(item), open))
            .unwrap();
    };
    let (ours, theirs) = romevi_link::memory::pipe();
    let mut stream = Wire::over(ours).unwrap();
    let mut game = Wire::over(theirs).unwrap();
    let mut read = || {
        let head = game.read().unwrap();
        let length = head.strip_prefix("DATA ").unwrap().parse().unwrap();
        match ToClient::decode(&game.read_bytes(length).unwrap()).unwrap() {
            ToClient::Order(Order::Unlocks(told)) => told,
            other => panic!("{other:?}"),
        }
    };
    let mut sent = 0;
    hub.push_unlocks(&mut stream, id, &mut sent).unwrap();
    assert_eq!(sent, 0, "no rule, nothing to send");
    set(LIVERY, Some(true));
    set(rim, Some(false));
    hub.push_unlocks(&mut stream, id, &mut sent).unwrap();
    let newest = sent;
    // Nothing changed: not sent again, so the next one read is the empty one below.
    hub.push_unlocks(&mut stream, id, &mut sent).unwrap();
    assert_eq!(sent, newest);
    set(LIVERY, None);
    set(rim, None);
    hub.push_unlocks(&mut stream, id, &mut sent).unwrap();
    let both = Unlocks {
        on: vec![joaat(LIVERY)],
        off: vec![joaat(rim)],
    };
    assert_eq!([read(), read()], [both, Unlocks::default()]);
}

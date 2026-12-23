// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetGameSystem`, `IsGameSystemEnabled` and `GetGameSystems` as resources use them (the
//! fixture in `tests.rs`), on a server whose seats are made directly.
use super::tests::{Fixture, player, run, seen, turn};
use crate::app::{Seat, SeatLink};
use romevi_session::PlayerId;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

const SCRIPT: &str = r#"
    local kept
    Command.Register('set', function(_, args)
        local enabled = nil
        if args[3] == 'on' then enabled = true elseif args[3] == 'off' then enabled = false end
        local ok, why = Player.Get(tonumber(args[1])):SetGameSystem(args[2], enabled)
        seen('set', ok, why)
    end)
    Command.Register('is', function(_, args)
        seen('is', Player.Get(tonumber(args[1])):IsGameSystemEnabled(args[2]))
    end)
    Command.Register('all', function(_, args)
        local systems = Player.Get(tonumber(args[1])):GetGameSystems()
        seen('all', systems.phone, systems.atms, systems.character_wheel, systems.map_revealed)
    end)
    Command.Register('mistakes', function()
        local player = Player.Get(1)
        local _, typed = pcall(player.SetGameSystem, player, 7, true)
        local _, unknown = pcall(player.SetGameSystem, player, 'phnoe', false)
        local _, wrong = pcall(player.SetGameSystem, player, 'phone', 'off')
        local _, asked = pcall(player.IsGameSystemEnabled, player, 'weapon_whel')
        local _, wheel = pcall(player.SetGameSystem, player, 'character_wheel', true)
        seen('mistakes', tostring(typed), tostring(unknown), tostring(wrong), tostring(asked),
            tostring(wheel))
    end)
    Command.Register('keep', function() kept = Player.Get(2) end)
    Command.Register('left', function()
        local ok, why = kept:SetGameSystem('phone', false)
        seen('left', ok, why, kept:IsGameSystemEnabled('phone'), kept:GetGameSystems() == nil)
    end)
"#;

/// A server with seats for players 1 and 2, and a resource on it.
fn server() -> crate::Server {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    for number in [1, 2] {
        server.shared.world(|lobby| {
            let link = SeatLink::new(format!("token-{number}"), None);
            let connection = lobby.connect();
            lobby.seats.insert(
                PlayerId::new(number),
                Seat::new(link, connection, Instant::now()),
            );
        });
    }
    server
}

#[test]
fn a_resource_sets_one_player_s_game_systems() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "set 1 phone off");
    run(&mut host, "set 1 atms off");
    run(&mut host, "is 1 phone");
    run(&mut host, "is 2 phone");
    run(&mut host, "all 1");
    run(&mut host, "set 1 phone");
    run(&mut host, "is 1 phone");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("set"), json!(true), json!(null)],
            vec![json!("set"), json!(true), json!(null)],
            vec![json!("is"), json!(false)],
            vec![json!("is"), json!(true)],
            // The map's switches are no names a resource sets for one player, and the character
            // wheel is no game system at all.
            vec![
                json!("all"),
                json!(false),
                json!(false),
                json!(null),
                json!(null)
            ],
            vec![json!("set"), json!(true), json!(null)],
            vec![json!("is"), json!(true)],
        ]
    );
    // The server's own record agrees.
    let theirs = server.shared.features_for(PlayerId::new(1));
    assert_eq!(theirs.switch("atms"), Some(false));
    assert_eq!(theirs.switch("phone"), Some(true));
}

#[test]
fn an_unlock_reaches_only_its_player_and_ends_with_the_resource() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "set 1 unlock_vehicle_liveries off");
    let hub = &server.shared;
    let liveries = |number| {
        hub.features_for(PlayerId::new(number))
            .switch("unlock_vehicle_liveries")
    };
    assert_eq!((liveries(1), liveries(2)), (Some(false), Some(true)));
    // The other kinds are as the owner set them.
    let theirs = hub.features_for(PlayerId::new(1));
    assert_eq!(theirs.switch("unlock_vehicle_parts"), Some(true));
    host.stop_all();
    assert_eq!((liveries(1), liveries(2)), (Some(true), Some(true)));
}

#[test]
fn body_loot_and_weapon_drops_are_set_for_one_player() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "set 1 body_loot off");
    run(&mut host, "set 1 weapon_drops off");
    let hub = &server.shared;
    let told = |number| {
        let theirs = hub.features_for(PlayerId::new(number));
        ["body_loot", "weapon_drops", "trunk_loot"].map(|name| theirs.switch(name))
    };
    assert_eq!(told(1), [Some(false), Some(false), Some(true)]);
    assert_eq!(told(2), [Some(true); 3]);
    host.stop_all();
    assert_eq!(told(1), [Some(true); 3]);
}

#[test]
fn world_loot_is_set_for_one_player_over_the_owner_s() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let hub = &server.shared;
    let told = || [1, 2].map(|number| hub.features_for(PlayerId::new(number)).switch("world_loot"));
    assert_eq!(told(), [Some(true); 2], "on unless the owner turns it off");
    run(&mut host, "set 1 world_loot off");
    assert_eq!(told(), [Some(false), Some(true)]);
    host.stop_all();
    assert_eq!(told(), [Some(true); 2]);
}

#[test]
fn one_jeweler_s_robbery_is_opened_for_a_player_where_nothing_else_is_to_take() {
    let server = server();
    let set = |name: &str, value: &str| {
        let mut convars = server.shared.convars.write().unwrap();
        convars.insert(name.to_owned(), value.to_owned());
    };
    set("world_loot", "off");
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let hub = &server.shared;
    let told = |number| {
        let theirs = hub.features_for(PlayerId::new(number));
        ["world_loot", "jewelry_store_loot", "safe_loot"].map(|name| theirs.switch(name))
    };
    assert_eq!(told(1), [Some(false); 3], "both follow world_loot");
    run(&mut host, "set 1 jewelry_store_loot on");
    assert_eq!(told(1), [Some(false), Some(true), Some(false)]);
    assert_eq!(told(2), [Some(false); 3]);
    host.stop_all();
    assert_eq!(told(1), [Some(false); 3]);
}

#[test]
fn mistakes_in_the_arguments_raise_and_a_player_who_left_is_gone() {
    let server = server();
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "mistakes");
    let mistakes = seen(&mut host);
    let text = |index: usize| mistakes[0][index].as_str().unwrap().to_owned();
    assert!(
        text(1).contains("argument 1 (name) must be a string"),
        "{}",
        text(1)
    );
    assert!(
        text(2).contains("'phnoe' is no game system") && text(2).contains("did you mean 'phone'"),
        "{}",
        text(2)
    );
    assert!(
        text(3).contains("argument 2 (enabled) must be a boolean"),
        "{}",
        text(3)
    );
    assert!(
        text(4).contains("did you mean 'weapon_wheel'"),
        "{}",
        text(4)
    );
    // The character wheel is always off: no resource turns it on.
    assert!(
        text(5).contains("'character_wheel' is no game system"),
        "{}",
        text(5)
    );
    // Player 2 leaves: their object answers as one who is gone.
    run(&mut host, "keep");
    server.shared.world(|lobby| lobby.remove(PlayerId::new(2)));
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "left");
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("left"),
            json!(false),
            json!("gone"),
            json!(false),
            json!(true)
        ]]
    );
}

#[test]
fn a_bucket_s_game_systems_and_a_stopped_resource_s_rules() {
    let server = server();
    let fixture = Fixture::new(
        r#"
        Command.Register('match', function()
            local bucket = Bucket.Get(0)
            seen('match', bucket:SetGameSystem('phone', false), bucket:SetGameSystem('atms', false),
                Player.Get(1):SetGameSystem('phone', true))
            seen('read', bucket:IsGameSystemEnabled('phone'), bucket:GetGameSystems().atms,
                Player.Get(1):IsGameSystemEnabled('phone'), Player.Get(2):IsGameSystemEnabled('phone'))
            local _, unknown = pcall(bucket.SetGameSystem, bucket, 'phnoe', false)
            seen('unknown', tostring(unknown))
        end)
    "#,
    );
    let mut host = fixture.host(Some(Arc::downgrade(&server.shared)));
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "match");
    let saw = seen(&mut host);
    assert_eq!(
        saw[0],
        [json!("match"), json!(true), json!(true), json!(true)]
    );
    assert_eq!(
        saw[1],
        [
            json!("read"),
            json!(false),
            json!(false),
            json!(true),
            json!(false)
        ]
    );
    assert!(
        saw[2][1].as_str().unwrap().contains("did you mean 'phone'"),
        "{:?}",
        saw[2]
    );
    // The resource stops: every rule it set goes, and the owner's switches hold again.
    host.stop_all();
    let hub = &server.shared;
    assert_eq!(hub.features_for(PlayerId::new(1)), hub.features());
    assert_eq!(hub.features_in_bucket(0), hub.features());
}

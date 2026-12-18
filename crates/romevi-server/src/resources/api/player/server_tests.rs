// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Streets`, `Command.OnReply` and the shared world's settings as resources use them (the
//! fixture in `tests.rs`).
use super::tests::{Fixture, player, run, seen, tick, turn};
use crate::resources::host::Host;
use romevi_session::resource::Event;
use serde_json::json;

#[test]
fn resources_refuse_street_proposals_by_answering_false_and_keep_models_out() {
    let fixture = Fixture::new(
        r#"
        Streets.OnProposed(function(player, proposal)
            seen('proposed', player.Id, proposal.model, proposal.kind, proposal.position.x)
            return proposal.kind ~= 'ped'
        end)
        Streets.OnProposed(function()
            Thread.Wait(5)
            return false
        end)
        Command.Register('models', function()
            assert(Streets.SetModelAllowed('airbus', false))
            assert(Streets.SetModelAllowed(Hash.Model('airbus'), true))
            assert(not pcall(Streets.SetModelAllowed, '', false))
            assert(not pcall(Streets.SetModelAllowed, 'airbus'))
            seen('models')
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "models");
    assert_eq!(seen(&mut host), [vec![json!("models")]]);
    assert!(host.street_heard());
    let proposal = |kind: &str| {
        Event::new(
            "romevi:streetEntity",
            vec![json!({"model": 77, "kind": kind, "position": [3.0, 4.0, 5.0]})],
        )
        .unwrap()
    };
    // A handler that waits before it answers has allowed; one false is enough.
    assert!(!host.street(&proposal("vehicle"), 2), "allowed");
    assert!(host.street(&proposal("ped"), 2), "refused");
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("proposed"),
                json!(2),
                json!(77),
                json!("vehicle"),
                json!(3.0)
            ],
            vec![
                json!("proposed"),
                json!(2),
                json!(77),
                json!("ped"),
                json!(3.0)
            ],
        ]
    );
}

#[test]
fn a_command_s_reply_to_a_player_reaches_command_on_reply_with_the_player() {
    let fixture = Fixture::new(
        r#"
        Command.OnReply(function(player, text)
            Thread.Wait(1)
            seen('reply', player.Id, text)
        end)
        Command.Register('who', function(player, args, raw)
            seen('who', player and player.Id, raw, args[1] and args[1].Id)
        end, { params = { { name = 'target', type = 'player' } } })
        Command.Register('secret', function() end, { restricted = true })
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    let typed = |host: &mut Host, line: &str| {
        host.player_command(2, line);
        turn(host);
    };
    typed(&mut host, "/who 1");
    typed(&mut host, "/secret");
    tick(&mut host, 5);
    let replies = seen(&mut host);
    assert_eq!(
        replies[0],
        [json!("who"), json!(2), json!("/who 1"), json!(1)]
    );
    assert_eq!(replies[1][0..2], [json!("reply"), json!(2)]);
    assert!(replies[1][2].as_str().is_some_and(|text| !text.is_empty()));
}

#[test]
fn the_shared_world_s_settings_read_as_the_server_uses_them() {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 6,
        key: String::new(),
    })
    .unwrap();
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("population_crowd".into(), "0.5".into());
    let fixture = Fixture::new(
        r#"
        Command.Register('settings', function()
            seen(Server.GetSetting('sv_maxclients', 0), Server.GetSetting('population_crowd', 1.0),
                Server.GetSetting('hit_rewind_ms', 0), Server.GetSetting('telemetry', false),
                Server.GetSetting('street_cell_peds'), Server.GetSetting('unset_thing', 'none'))
        end)
        "#,
    );
    let mut host = fixture.host(Some(std::sync::Arc::downgrade(&server.shared)));
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "settings");
    let rewind = crate::world::fights::DEFAULT_REWIND_MS;
    assert_eq!(
        seen(&mut host),
        [vec![
            json!(6),
            json!(0.5),
            json!(rewind),
            json!(crate::world::Settings::from_convars(&Default::default()).telemetry),
            json!(crate::world::streets::DEFAULT_CELL_PEDS.to_string()),
            json!("none"),
        ]]
    );
}

#[test]
fn a_player_s_ping_is_nil_without_a_connection_to_measure() {
    let fixture = Fixture::new(
        r#"
        Command.Register('ping', function(player)
            seen('ping', player.Id, player:GetPing() == nil)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    host.player_command(1, "/ping");
    turn(&mut host);
    tick(&mut host, 5);
    assert_eq!(seen(&mut host)[0], [json!("ping"), json!(1), json!(true)]);
}

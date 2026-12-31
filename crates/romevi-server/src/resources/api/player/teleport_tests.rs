// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:SetPosition` with and without a heading: a Vector4 turns the player to its w, anything
//! else leaves the way they face.

use super::tests::{Fixture, player, run, seen, taken, turn};
use crate::resources::host::{Host, WorldAction};
use serde_json::json;

/// How near a heading read back from the order must be to the one meant, in radians.
const CLOSE: f64 = 1e-5;

/// A host of `fixture`'s resource whose player 2 is spawned in the server's world.
fn spawned(fixture: &Fixture) -> Host {
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    host.in_world(2, true);
    turn(&mut host);
    run(&mut host, "spawn");
    let spawn = taken(&mut host, 2, "spawn")
        .pop()
        .expect("the spawn is sent");
    let token = spawn[0]["token"].as_str().unwrap().to_owned();
    let answer =
        romevi_session::packet::ToServer::Spawned(romevi_session::order::Spawned { token });
    host.push(2, &answer.encode().unwrap()).unwrap();
    let prepared = turn(&mut host)
        .into_iter()
        .find_map(|action| match action {
            WorldAction::Enter { prepared, .. } => Some(prepared),
            _ => None,
        })
        .expect("enter the world");
    host.entered(2, &prepared);
    turn(&mut host);
    seen(&mut host);
    host
}

const SCRIPT: &str = r#"
    Command.Register('spawn', function() assert(Player.Get(2):Spawn(Vector4(1, 2, 10, 0))) end)
    Command.Register('face', function() assert(Player.Get(2):SetPosition(Vector4(4, 5, 6, 450))) end)
    Command.Register('keep', function() assert(Player.Get(2):SetPosition(Vector3(7, 8, 9))) end)
    Command.Register('wrong', function()
        local two = Player.Get(2)
        for _, w in ipairs({ 0 / 0, math.huge, -math.huge }) do
            local ok, why = pcall(two.SetPosition, two, Vector4(4, 5, 6, w))
            assert(not ok and why:find('number of degrees'), why)
        end
        seen('refused')
    end)
"#;

#[test]
fn a_vector4_turns_the_player_to_its_heading_in_radians() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = spawned(&fixture);
    let actions = run(&mut host, "face");
    let teleport = taken(&mut host, 2, "teleport")
        .pop()
        .expect("the move is sent");
    assert_eq!(teleport[0]["position"], json!([4.0, 5.0, 6.0]));
    // 450 degrees is a quarter turn.
    let heading = teleport[0]["heading"].as_f64().unwrap();
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < CLOSE,
        "{heading}"
    );
    let told = actions.iter().find_map(|action| match action {
        WorldAction::Teleport(2, [4.0, 5.0, 6.0], heading) => Some(*heading),
        _ => None,
    });
    let told = told.flatten().expect("the world is told the heading");
    assert!((f64::from(told) - std::f64::consts::FRAC_PI_2).abs() < CLOSE);
}

#[test]
fn a_vector3_leaves_the_way_the_player_faces() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = spawned(&fixture);
    let actions = run(&mut host, "keep");
    let teleport = taken(&mut host, 2, "teleport")
        .pop()
        .expect("the move is sent");
    assert_eq!(teleport[0], json!({"position": [7.0, 8.0, 9.0]}));
    assert!(
        actions
            .iter()
            .any(|action| matches!(action, WorldAction::Teleport(2, [7.0, 8.0, 9.0], None)))
    );
}

#[test]
fn a_heading_that_is_no_number_of_degrees_raises() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = spawned(&fixture);
    run(&mut host, "wrong");
    assert_eq!(seen(&mut host), [vec![json!("refused")]]);
    assert!(taken(&mut host, 2, "teleport").is_empty());
}

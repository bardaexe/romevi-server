// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player.LoadingScreen` and `player.SkyCamera` as a resource uses them, with a fake game.

use std::time::Instant;

use romevi_session::packet::{ToClient, ToServer};
use romevi_session::sky::{Camera, Stage, Told, Wish};
use serde_json::json;

use super::tests::{Fixture, player, run, seen, turn};
use crate::resources::host::Host;
use crate::world::sky::ANSWER_WITHIN;

const SCRIPT: &str = r#"
    local function ended(what)
        return function() seen(what, 'done') end, function(why) seen(what, why) end
    end
    Command.Register('hide', function() Player.Get(1).LoadingScreen:Hide():Then(ended('hide')) end)
    Command.Register('rise', function()
        Player.Get(1).SkyCamera:Rise({ position = Vector3(10, 20, 5), height = 300, angle = 60, seconds = 2 }):Then(ended('rise'))
    end)
    Command.Register('land', function() Player.Get(1).SkyCamera:Land():Then(ended('land')) end)
    Command.Register('state', function()
        local screen, camera = Player.Get(1).LoadingScreen, Player.Get(1).SkyCamera
        seen('state', screen:IsShown(), camera:GetState(), camera:IsSupported())
    end)
    Command.Register('wrong', function()
        local camera = Player.Get(1).SkyCamera
        for _, options in ipairs({ { height = 5 }, { angle = 10 }, { speed = 1 }, { limit = 5000 } }) do
            seen('wrong', (pcall(camera.Rise, camera, options)))
        end
    end)
    LoadingScreen.OnHidden(function(player) seen('hidden', player.Id) end)
    SkyCamera.OnUp(function(player) seen('up', player.Id) end)
"#;

fn push(host: &mut Host, packet: ToServer) {
    host.push(1, &packet.encode().unwrap()).unwrap();
    turn(host);
}

/// The last wish player 1's game was sent since the last call.
fn wished(host: &mut Host) -> Option<Wish> {
    let bytes = host.pull(1);
    romevi_session::packet::lines(&bytes)
        .filter_map(|line| match ToClient::decode(line) {
            Ok(ToClient::Sky(wish)) => Some(wish),
            _ => None,
        })
        .last()
}

fn told(serial: u32, screen: bool, camera: Stage) -> ToServer {
    ToServer::SkyTold(Told {
        serial,
        screen,
        camera,
    })
}

#[test]
fn calls_reach_the_game_and_its_words_settle_the_promises() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "state");
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("state"),
            json!(false),
            json!(null),
            json!(false)
        ]]
    );
    // Asked before the game answered: sent once it has.
    run(&mut host, "hide");
    assert_eq!(wished(&mut host), None);
    push(&mut host, ToServer::SkySupport { camera: true });
    let wish = wished(&mut host).unwrap();
    assert_eq!((wish.screen, wish.camera), (Some(false), Camera::Auto));
    push(&mut host, told(0, true, Stage::Rising));
    push(&mut host, told(wish.serial, false, Stage::Up));
    let heard = seen(&mut host);
    assert!(heard.contains(&vec![json!("hide"), json!("done")]));
    assert!(heard.contains(&vec![json!("hidden"), json!(1)]));
    run(&mut host, "rise");
    let wish = wished(&mut host).unwrap();
    let Camera::Up(over) = wish.camera else {
        panic!("up: {wish:?}");
    };
    assert_eq!(over.at, Some([10.0, 20.0, 5.0]));
    assert_eq!((over.height, over.angle, over.ms), (300.0, 60.0, 2000));
    push(&mut host, told(wish.serial, false, Stage::Up));
    assert_eq!(seen(&mut host), [vec![json!("rise"), json!("done")]]);
    // Nobody spawned them yet.
    run(&mut host, "land");
    assert_eq!(seen(&mut host), [vec![json!("land"), json!("not-spawned")]]);
    run(&mut host, "state");
    assert_eq!(
        seen(&mut host),
        [vec![json!("state"), json!(false), json!("up"), json!(true)]]
    );
}

#[test]
fn an_older_game_hears_nothing_and_the_calls_say_so() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "rise");
    host.sky_maintain(Instant::now() + ANSWER_WITHIN);
    turn(&mut host);
    run(&mut host, "hide");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("rise"), json!("unsupported")],
            vec![json!("hide"), json!("unsupported")]
        ]
    );
    assert_eq!(wished(&mut host), None);
}

#[test]
fn options_out_of_their_bounds_raise() {
    let fixture = Fixture::new(SCRIPT);
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "wrong");
    assert_eq!(seen(&mut host), vec![vec![json!("wrong"), json!(false)]; 4]);
}

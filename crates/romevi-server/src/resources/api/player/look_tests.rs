// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The look methods of `Player` and the spawn hold, as resources use them: real resources in
//! the resource host, which the tests drive as the server does; the game's answers are pushed
//! as its packets.
use super::tests::{Fixture, player, run, seen, taken, turn};
use crate::resources::host::Host;
use crate::world::looks::{ANSWER_WITHIN, JOIN_WAIT};
use romevi_session::Look;
use romevi_session::packet::ToServer;
use serde_json::{Value, json};
use std::time::Instant;

/// A street people's male body, and a head and its eyes of it.
const BODY: u64 = 0xF696_E2E6_6386_F821;
const HEAD: u32 = 0xE90B_86E6;
const EYES: u32 = 0x9656_D27C;

/// The resource's look, in Lua.
const LOOK: &str = "{ model = 0xF696E2E66386F821, pieces = { 0xE90B86E6, 0x9656D27C } }";

/// Player `id`'s game answers look order `token`.
fn answer(host: &mut Host, id: u64, token: u64, made: bool, missing: Vec<u32>) {
    let packet = ToServer::LookMade {
        token: token as u32,
        made,
        missing,
        heightless: false,
    };
    host.push(id, &packet.encode().unwrap()).unwrap();
    turn(host);
}

/// The look orders (`look`) waiting for player `id`'s game, taken out.
fn looks_for(host: &mut Host, id: u64) -> Vec<Value> {
    taken(host, id, "look")
        .into_iter()
        .map(|args| args[0].clone())
        .collect()
}

#[test]
fn set_look_orders_the_game_and_settles_on_its_answer() {
    let fixture = Fixture::new(&format!(
        r#"
        Command.Register('become', function()
            local one = Player.Get(1)
            local ok, why = pcall(one.SetSkin, one, {{ model = 0, pieces = {{}} }})
            assert(not ok and why:find('model'), why)
            ok, why = pcall(one.SetSkin, one, {{ model = 5, pieces = {{ 7, 7 }} }})
            assert(not ok and why:find('twice'), why)
            ok, why = pcall(one.SetSkin, one, {{ model = 5, colour = 3 }})
            assert(not ok, 'an unknown field')
            one:SetSkin({LOOK}):Then(function(result)
                seen('made', result.made, result.missing[1], one:GetSkin().model == 0xF696E2E66386F821)
            end)
            seen('asked', one:GetSkin() == nil)
        end)
        "#
    ));
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "become");
    assert_eq!(seen(&mut host), [vec![json!("asked"), json!(true)]]);
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0]["model"], json!(BODY));
    assert_eq!(orders[0]["pieces"], json!([HEAD, EYES]));
    let token = orders[0]["token"].as_u64().unwrap();
    // Another player's game cannot answer it.
    host.players(vec![player(1), player(2)]);
    answer(&mut host, 2, token, true, vec![]);
    assert!(seen(&mut host).is_empty());
    answer(&mut host, 1, token, true, vec![EYES]);
    assert_eq!(
        seen(&mut host),
        [vec![json!("made"), json!(true), json!(EYES), json!(true)]]
    );
    // Every game hears it.
    for id in [1, 2] {
        let heard = taken(&mut host, id, "looks");
        assert_eq!(
            heard.last().unwrap()[0]["looks"],
            json!([[1, BODY, [HEAD, EYES]]])
        );
    }
}

#[test]
fn a_look_order_ends_as_gone_or_timeout() {
    let fixture = Fixture::new(&format!(
        r#"
        Command.Register('become', function()
            for _, id in ipairs({{ 1, 2 }}) do
                Player.Get(id):SetSkin({LOOK}):Then(nil, function(why) seen('ended', id, why) end)
            end
        end)
        "#
    ));
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "become");
    host.players(vec![player(2)]);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![json!("ended"), json!(1), json!("gone")]]
    );
    host.look_maintain(Instant::now() + ANSWER_WITHIN);
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![json!("ended"), json!(2), json!("timeout")]]
    );
}

#[test]
fn a_held_spawn_waits_until_every_hold_lets_go() {
    let fixture = Fixture::new(
        r#"
        Player.OnJoining(function(player)
            seen('held', player:SetSpawnHold(true))
            player:Spawn(Vector3(1, 2, 10))
        end)
        Command.Register('again', function() Player.Get(1):Spawn(Vector3(3, 4, 10)) end)
        Command.Register('free', function() seen('freed', Player.Get(1):SetSpawnHold(false)) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    host.in_world(1, true);
    turn(&mut host);
    assert_eq!(seen(&mut host), [vec![json!("held"), json!(true)]]);
    assert!(taken(&mut host, 1, "spawn").is_empty(), "held");
    // A later spawn replaces the one that waits.
    run(&mut host, "again");
    assert!(taken(&mut host, 1, "spawn").is_empty(), "still held");
    run(&mut host, "free");
    assert_eq!(seen(&mut host), [vec![json!("freed"), json!(true)]]);
    let spawns = taken(&mut host, 1, "spawn");
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0][0]["x"].as_f64(), Some(3.0));
}

#[test]
fn a_hold_goes_with_its_resource() {
    let fixture = Fixture::new(
        r#"
        Player.OnJoining(function(player) player:SetSpawnHold(true) end)
        Command.Register('spawn', function() Player.Get(1):Spawn(Vector3(1, 2, 10)) end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    host.in_world(1, true);
    turn(&mut host);
    run(&mut host, "spawn");
    assert!(taken(&mut host, 1, "spawn").is_empty(), "held");
    host.console("stop mode").unwrap();
    turn(&mut host);
    assert_eq!(taken(&mut host, 1, "spawn").len(), 1, "the hold went");
}

#[test]
fn a_preview_is_ordered_and_goes_when_its_resource_stops() {
    let fixture = Fixture::new(&format!(
        r#"
        Command.Register('show', function()
            Player.Get(1):PreviewSkin({LOOK}, Vector3(5, 6, 7), 90):Then(function(result)
                seen('shown', result.made)
            end)
        end)
        "#
    ));
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "show");
    let shown = taken(&mut host, 1, "lookPreview");
    assert_eq!(shown.len(), 1);
    let order = &shown[0][0];
    assert_eq!(order["model"], json!(BODY));
    assert_eq!(order["position"], json!([5.0, 6.0, 7.0]));
    let heading = order["heading"].as_f64().unwrap();
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-5,
        "{heading}"
    );
    answer(&mut host, 1, order["token"].as_u64().unwrap(), true, vec![]);
    assert_eq!(seen(&mut host), [vec![json!("shown"), json!(true)]]);
    host.console("stop mode").unwrap();
    turn(&mut host);
    let removed = taken(&mut host, 1, "lookPreview");
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0][0]["model"], json!(0));
}

/// A host on a server whose looks store keeps `acc1`'s look.
fn host_with_kept_look(fixture: &Fixture, server: &crate::Server) -> Host {
    server
        .shared
        .looks()
        .save("acc1", &Look::new(BODY, vec![HEAD]))
        .unwrap();
    fixture.host(Some(std::sync::Arc::downgrade(&server.shared)))
}

fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn a_returning_player_is_made_their_kept_look_before_the_spawn() {
    let fixture = Fixture::new(
        r#"
        Player.OnJoining(function(player)
            local look = player:GetSkin()
            seen('joining', look and #look.pieces)
            player:Spawn(Vector3(1, 2, 10))
        end)
        "#,
    );
    let server = server();
    let mut host = host_with_kept_look(&fixture, &server);
    host.players(vec![player(1)]);
    turn(&mut host);
    assert_eq!(seen(&mut host), [vec![json!("joining"), json!(1)]]);
    host.in_world(1, true);
    turn(&mut host);
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders.len(), 1, "the kept look is made first");
    assert!(taken(&mut host, 1, "spawn").is_empty(), "the spawn waits");
    answer(
        &mut host,
        1,
        orders[0]["token"].as_u64().unwrap(),
        true,
        vec![],
    );
    assert_eq!(taken(&mut host, 1, "spawn").len(), 1, "then it goes");
}

#[test]
fn a_kept_look_the_game_never_makes_holds_the_spawn_only_for_a_while() {
    let fixture = Fixture::new(
        r#"
        Player.OnJoining(function(player) player:Spawn(Vector3(1, 2, 10)) end)
        "#,
    );
    let server = server();
    let mut host = host_with_kept_look(&fixture, &server);
    host.players(vec![player(1)]);
    host.in_world(1, true);
    turn(&mut host);
    assert!(taken(&mut host, 1, "spawn").is_empty(), "the spawn waits");
    host.look_maintain(Instant::now() + JOIN_WAIT);
    turn(&mut host);
    assert_eq!(taken(&mut host, 1, "spawn").len(), 1, "the wait is over");
}

/// A colour key of the eyes.
const COLOUR: u32 = 0x55AA_1234;

#[test]
fn a_skin_s_colours_go_to_the_games_and_come_back() {
    let fixture = Fixture::new(
        r#"
        Command.Register('colour', function()
            local one = Player.Get(1)
            local skin = { model = 0xF696E2E66386F821, pieces = { 0xE90B86E6, 0x9656D27C } }
            skin.variants = { [0x12345678] = 5 }
            local ok, why = pcall(one.SetSkin, one, skin)
            assert(not ok and why:find('not one of'), why)
            skin.variants = { [0x9656D27C] = 0 }
            ok, why = pcall(one.SetSkin, one, skin)
            assert(not ok and why:find('not 0'), why)
            skin.variants = { [0x9656D27C] = 0x55AA1234 }
            one:SetSkin(skin):Then(function()
                local now = one:GetSkin()
                seen('made', now.variants[0x9656D27C])
            end)
            one:PreviewSkin(skin)
        end)
        Command.Register('plain', function()
            local one = Player.Get(1)
            one:SetSkin({ model = 0xF696E2E66386F821, pieces = { 0xE90B86E6 } }):Then(function()
                seen('plain', one:GetSkin().variants == nil)
            end)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1), player(2)]);
    turn(&mut host);
    run(&mut host, "colour");
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders[0]["variants"], json!([[EYES, COLOUR]]));
    let previews = taken(&mut host, 1, "lookPreview");
    assert_eq!(previews[0][0]["variants"], json!([[EYES, COLOUR]]));
    let token = orders[0]["token"].as_u64().unwrap();
    answer(&mut host, 1, token, true, vec![]);
    assert_eq!(seen(&mut host), [vec![json!("made"), json!(COLOUR)]]);
    let heard = taken(&mut host, 2, "looks");
    assert_eq!(
        heard.last().unwrap()[0]["variants"],
        json!([[1, [[EYES, COLOUR]]]])
    );
    run(&mut host, "plain");
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders[0].get("variants"), None, "no colours, none sent");
    let token = orders[0]["token"].as_u64().unwrap();
    answer(&mut host, 1, token, true, vec![]);
    assert_eq!(seen(&mut host), [vec![json!("plain"), json!(true)]]);
}

#[test]
fn a_look_is_kept_for_the_account_only_once_made() {
    let fixture = Fixture::new(&format!(
        r#"
        Command.Register('become', function() Player.Get(1):SetSkin({LOOK}) end)
        Command.Register('plain', function() Player.Get(1):ClearSkin() end)
        "#
    ));
    let server = server();
    let mut host = fixture.host(Some(std::sync::Arc::downgrade(&server.shared)));
    let mut guest = player(2);
    guest.account = None;
    host.players(vec![player(1), guest]);
    turn(&mut host);
    run(&mut host, "become");
    let token = looks_for(&mut host, 1)[0]["token"].as_u64().unwrap();
    let store = server.shared.looks();
    assert_eq!(store.load("acc1"), Ok(None), "not before it is made");
    answer(&mut host, 1, token, true, vec![]);
    assert_eq!(
        store.load("acc1"),
        Ok(Some(Look::new(BODY, vec![HEAD, EYES])))
    );
    run(&mut host, "plain");
    let token = looks_for(&mut host, 1)[0]["token"].as_u64().unwrap();
    answer(&mut host, 1, token, true, vec![]);
    assert_eq!(store.load("acc1"), Ok(None));
}

#[test]
fn a_height_travels_with_the_skin_and_a_game_without_it_says_so() {
    let fixture = Fixture::new(
        r#"
        local BODY = 0xF696E2E66386F821
        Command.Register('tall', function()
            local one = Player.Get(1)
            for _, wrong in ipairs({ 180, 141, 197, 0, 187.5, '187' }) do
                local ok, why = pcall(one.SetSkin, one, { model = BODY, height = wrong })
                assert(not ok and why:find('height'), tostring(why))
            end
            one:PreviewSkin({ model = BODY, height = 162 }, Vector3(1, 2, 3))
            one:SetSkin({ model = BODY, pieces = { 7 }, height = 187 }):Then(function(result)
                seen('made', result.made, result.reason, one:GetSkin().height)
            end)
        end)
        Command.Register('own', function()
            local one = Player.Get(1)
            one:SetSkin({ model = BODY, pieces = { 7 } }):Then(function(result)
                seen('own', result.made, result.reason == nil, one:GetSkin().height == nil)
            end)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "tall");
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders[0]["height"], json!(187));
    let previews = taken(&mut host, 1, "lookPreview");
    assert_eq!(previews[0][0]["height"], json!(162));
    let packet = ToServer::LookMade {
        token: orders[0]["token"].as_u64().unwrap() as u32,
        made: true,
        missing: vec![],
        heightless: true,
    };
    host.push(1, &packet.encode().unwrap()).unwrap();
    turn(&mut host);
    assert_eq!(
        seen(&mut host),
        [vec![
            json!("made"),
            json!(true),
            json!("unsupported"),
            json!(187)
        ]]
    );
    let heard = taken(&mut host, 1, "looks");
    assert_eq!(heard.last().unwrap()[0]["heights"], json!([[1, 187]]));
    run(&mut host, "own");
    let orders = looks_for(&mut host, 1);
    assert_eq!(orders[0].get("height"), None, "no height, none sent");
    let token = orders[0]["token"].as_u64().unwrap();
    answer(&mut host, 1, token, true, vec![]);
    assert_eq!(
        seen(&mut host),
        [vec![json!("own"), json!(true), json!(true), json!(true)]]
    );
}

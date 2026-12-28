// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's frames and pages: the page examples, the focus taken back, in-game functions sent
//! and run.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, game_frame, player, seen_named};
use romevi_session::resource::Event;
use std::path::PathBuf;

/// The example the package ships (`examples/resources/[examples]/nui-demo`) starts as it is, and
/// its page and server script hold the conversation the guide describes.
#[test]
fn the_nui_demo_example_starts_and_talks_to_its_page() {
    use romevi_session::packet::{ToClient, ToServer};
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let mut host = Host::with_starts(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["nui-demo".into()],
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(host.running_names(), ["nui-demo"]);
    host.players(vec![player(1)]);
    let heard = |host: &mut Host| {
        // The server's turn: what the scripts said goes to the players' queues.
        host.outgoing();
        let bytes = host.pull(1);
        romevi_session::packet::lines(&bytes)
            .map(|line| ToClient::decode(line).unwrap())
            .collect::<Vec<_>>()
    };
    let call = |host: &mut Host, name: &str, id: u64| {
        let packet = ToServer::NuiCallback {
            resource: "nui-demo".into(),
            name: name.into(),
            id,
            body: serde_json::json!({ "note": "hello" }),
        };
        host.push(1, &packet.encode().unwrap()).unwrap();
    };
    heard(&mut host);
    // The page loads and says so: it is told who the player is, and shown the HUD.
    call(&mut host, "ready", 1);
    let packets = heard(&mut host);
    assert!(packets.iter().any(|packet| matches!(packet,
        ToClient::NuiReply { id: 1, status: 200, body } if body["clicks"] == 0)));
    assert!(packets.iter().any(|packet| matches!(packet,
        ToClient::NuiMessage { resource, data } if resource == "nui-demo" && data["action"] == "hud")));
    // The console opens the panel for the player, with the keyboard and the mouse.
    host.console("nui-demo 1").unwrap();
    let packets = heard(&mut host);
    assert!(packets.iter().any(|packet| matches!(packet,
        ToClient::NuiMessage { data, .. } if data["action"] == "panel" && data["open"] == true)));
    assert!(packets.iter().any(|packet| matches!(
        packet,
        ToClient::NuiFocus {
            focus: true,
            cursor: true,
            ..
        }
    )));
    // A button: the server counts it. Close: the focus goes back to the game.
    call(&mut host, "click", 2);
    assert!(heard(&mut host).iter().any(|packet| matches!(packet,
        ToClient::NuiReply { id: 2, status: 200, body } if body["clicks"] == 1)));
    call(&mut host, "close", 3);
    assert!(heard(&mut host).iter().any(|packet| matches!(
        packet,
        ToClient::NuiFocus {
            focus: false,
            cursor: false,
            ..
        }
    )));
    // A game that ends itself says so once; the server takes it as the player's word, to log.
    let ended = ToServer::Ended {
        reason: "ROME VI ran out of memory for natives".into(),
        resource: Some("nui-demo".into()),
        native: Some("PLAYER_PED_ID".into()),
    };
    host.push(1, &ended.encode().unwrap()).unwrap();
    assert!(heard(&mut host).is_empty());
}

/// A player who held Escape took the focus back from a page: the resource whose page it was hears
/// it, a resource without a page does not, and a game cannot make the hook run past the rate.
#[test]
fn a_focus_taken_back_reaches_the_resource_whose_page_it_was() {
    let fixture = Fixture::new();
    fixture.resource(
        "menu",
        "scripts = ['server.lua']\nui_page = 'ui.html'\nfiles = ['ui.html']",
        "Nui.OnFocusLost(function(player) seen('lost', player.Id) end)",
    );
    std::fs::write(fixture.0.join("menu/ui.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "tools",
        "scripts = ['server.lua']",
        "Nui.OnFocusLost(function(player) seen('tools', player.Id) end)",
    );
    let mut host = fixture.host(&["menu", "tools"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let released = |resource: &str| {
        romevi_session::packet::ToServer::NuiReleased {
            resource: resource.into(),
        }
        .encode()
        .unwrap()
    };
    host.push(1, &released("menu")).unwrap();
    host.push(1, &released("tools")).unwrap();
    host.push(1, &released("gone")).unwrap();
    host.outgoing();
    assert_eq!(
        seen_named(&mut host),
        [("lost".to_owned(), vec![serde_json::json!(1)])]
    );
    // Past the page calls' rate the rest are dropped, and the push is not refused.
    let many: Vec<u8> = (0..romevi_session::packet::MAX_PER_SECOND + 5)
        .flat_map(|_| {
            let mut line = released("menu");
            line.push(b'\n');
            line
        })
        .collect();
    host.push(1, &many).unwrap();
    host.outgoing();
    assert_eq!(
        seen_named(&mut host).len(),
        romevi_session::packet::MAX_PER_SECOND - 1
    );
}

/// The server closes: what a stop handler sends its page still goes out, and a resource whose page
/// is there is not said to have none.
#[test]
fn a_page_hears_its_resource_s_last_message_when_the_server_closes() {
    use romevi_session::packet::ToClient;
    let fixture = Fixture::new();
    fixture.resource(
        "menu",
        "scripts = ['server.lua']\nui_page = 'ui.html'\nfiles = ['ui.html']",
        "Resource.OnStopping(function(name)
            if name == Resource.Name then Nui.SendAll({ type = 'bye' }) end
        end)",
    );
    std::fs::write(fixture.0.join("menu/ui.html"), "<!doctype html>").unwrap();
    let mut host = fixture.host(&["menu"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    host.outgoing();
    host.packets.clear();
    host.stop_all();
    assert!(host.running_names().is_empty());
    host.outgoing();
    let (sent, _) = &host.packets[&1];
    let said: Vec<serde_json::Value> = sent
        .iter()
        .filter_map(|bytes| match ToClient::decode(bytes) {
            Ok(ToClient::NuiMessage { data, .. }) => Some(data),
            _ => None,
        })
        .collect();
    assert_eq!(said, [serde_json::json!({ "type": "bye" })]);
}

/// The in-game function example (`examples/resources/[examples]/hud-demo`) starts as it is, a
/// player's game gets it, and it runs there: the page hears the HUD, F7 opens the panel, and the
/// panel's button reaches the server as a report.
#[test]
fn the_hud_demo_example_runs_in_a_game() {
    use romevi_script::{Game, ingame::Runner};
    use romevi_session::packet::{Keys, Page, ToClient, ToServer};
    use std::{sync::Arc, time::Duration};

    struct Natives;
    impl Game for Natives {
        fn invoke(
            &self,
            _: &str,
            hash: u64,
            _: Vec<serde_json::Value>,
        ) -> Result<Vec<serde_json::Value>, String> {
            let name = romevi_natives::table().by_hash(hash).map(|n| n.name);
            Ok(match name {
                Some("PLAYER_PED_ID") => {
                    vec![serde_json::json!("0000000000000000000000000000000A")]
                }
                Some("GET_ENTITY_HEALTH") => vec![serde_json::json!(175)],
                Some("GET_ENTITY_COORDS") => {
                    vec![serde_json::json!({"x": 1.0, "y": 2.0, "z": 3.0})]
                }
                _ => vec![],
            })
        }
    }

    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let mut host = Host::with_starts(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["hud-demo".into()],
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1)]);
    host.outgoing();
    let mut game = Runner::new(Some(Arc::new(Natives)));
    let mut pages = Vec::new();
    let frame = |host: &mut Host, game: &mut Runner, keys: Keys, at: u64| {
        host.outgoing();
        for line in romevi_session::packet::lines(&host.pull(1)) {
            match ToClient::decode(line).unwrap() {
                ToClient::Define {
                    resource,
                    function,
                    compatible,
                } => game.define(&resource, &function, compatible),
                ToClient::Run {
                    resource,
                    task,
                    function,
                    args,
                } => game.run(&resource, task, &function, args),
                ToClient::Send {
                    resource,
                    task,
                    data,
                } => game.send(&resource, task, data),
                _ => {}
            }
        }
        game.frame(Duration::from_millis(at), keys, Duration::from_millis(50));
        let turn = game.take();
        assert!(turn.errors.is_empty(), "{:?}", turn.errors);
        let answers: Vec<ToServer> = turn.packets;
        if !answers.is_empty() {
            let bytes: Vec<u8> = answers
                .iter()
                .map(|answer| answer.encode().unwrap())
                .collect::<Vec<_>>()
                .join(&b'\n');
            host.push(1, &bytes).unwrap();
        }
        turn.pages
    };
    for at in 1..4 {
        pages.extend(frame(&mut host, &mut game, Keys::default(), at * 16));
    }
    let message = |action: &'static str| move |page: &Page| matches!(page, Page::Message { data, .. } if data["action"] == action);
    assert!(pages.iter().any(message("title")), "{pages:?}");
    assert!(pages.iter().any(|page| matches!(page,
        Page::Message { data, .. } if data["action"] == "health" && data["value"] == 175)));
    assert!(pages.iter().any(message("where")));
    // F7: the game opens the panel and gives it the focus, without the server.
    let f7 = Keys {
        held: vec![0x76],
        pressed: vec![0x76],
        released: vec![],
        ..Keys::default()
    };
    let opened = frame(&mut host, &mut game, f7, 80);
    assert!(
        opened
            .iter()
            .any(|page| matches!(page, Page::Focus { focus: true, .. })),
        "{opened:?}"
    );
    // The panel's button: answered in the game, reported to the server.
    assert!(game.takes("hud-demo", "ping"));
    game.callback("hud-demo", "ping", 5, &serde_json::json!({"text": "hello"}));
    let answered = frame(&mut host, &mut game, Keys::default(), 96);
    assert!(answered.iter().any(|page| matches!(
        page,
        Page::Reply {
            id: 5,
            status: 200,
            ..
        }
    )));
    frame(&mut host, &mut game, Keys::default(), 112);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

#[test]
fn after_a_refresh_a_connected_player_s_game_has_the_in_game_functions_before_their_runs() {
    use romevi_session::packet::ToServer;
    let fixture = Fixture::new();
    fixture.resource(
        "mode",
        "scripts = ['server.lua']",
        "
        local Clock = InGameFunction(function(hour) while true do Thread.Wait(1000) end end)
        local Effects = InGameFunction(function(accuracy) return accuracy * 2 end)
        Key.OnPressed('F5', function(player) end)
        local function join(player)
            Clock:Run(player, 12)
            player:Spawn(Vector3(1.0, 2.0, 10.0), 0.0)
        end
        Player.OnJoining(join)
        -- Started again with players in (a refresh): those already here.
        for _, player in ipairs(Player.All()) do join(player) end
        Player.OnSpawned(function(player)
            Effects:Run(player, 21):Then(function(doubled)
                seen('effects', true, doubled)
            end, function(why)
                seen('effects', false, why)
            end)
        end)
        ",
    );
    let mut host = fixture.host(&["mode"]);
    host.players(vec![player(1)]);
    host.in_world(1, true);
    let mut game = romevi_script::ingame::Runner::new(None);
    let mut at = 0;
    let mut frame = |host: &mut Host, game: &mut romevi_script::ingame::Runner| {
        at += 16;
        game_frame(host, game, at)
    };
    // The spawn is answered, and the server confirms it: `Player.OnSpawned` runs Effects.
    let spawn_and_confirm = |host: &mut Host, events: &[Event]| {
        let spawn = events
            .iter()
            .find(|event| event.name == "spawn")
            .expect("a spawn is ordered");
        let token = spawn.args[0]["token"].as_str().unwrap().to_owned();
        let answer = ToServer::Spawned(romevi_session::order::Spawned { token });
        host.push(1, &answer.encode().unwrap()).unwrap();
        let prepared = host
            .outgoing()
            .into_iter()
            .find_map(|action| match action {
                crate::resources::host::WorldAction::Enter { prepared, .. } => Some(prepared),
                _ => None,
            })
            .expect("the spawn is taken");
        host.entered(1, &prepared);
    };
    let (events, said) = frame(&mut host, &mut game);
    assert!(said.is_empty(), "{said:?}");
    spawn_and_confirm(&mut host, &events);
    let (_, said) = frame(&mut host, &mut game);
    assert!(said.is_empty(), "{said:?}");
    let (events, _) = frame(&mut host, &mut game);
    assert!(
        events.iter().any(|event| event.name == "effects"
            && event.args == [serde_json::json!(true), serde_json::json!(42)]),
        "{events:?}"
    );

    // Refreshed with the player in: the old definitions go, the new come before any run.
    host.console("refresh").unwrap();
    let mut events = Vec::new();
    for _ in 0..2 {
        let (heard, said) = frame(&mut host, &mut game);
        assert!(said.is_empty(), "{said:?}");
        events.extend(heard);
    }
    spawn_and_confirm(&mut host, &events);
    let mut events = Vec::new();
    for _ in 0..3 {
        let (heard, said) = frame(&mut host, &mut game);
        assert!(said.is_empty(), "no run failed: {said:?}");
        events.extend(heard);
    }
    assert!(
        events.iter().any(|event| event.name == "effects"
            && event.args == [serde_json::json!(true), serde_json::json!(42)]),
        "{events:?}"
    );

    // A game that lost them anyway (whatever lost them) says so: it gets the definitions
    // again and the run with them, once; the run succeeds.
    game.forget("mode");
    host.lifecycle(&Event::new("romevi:playerSpawned", vec![]).unwrap(), 1);
    let mut events = Vec::new();
    for _ in 0..4 {
        let (heard, said) = frame(&mut host, &mut game);
        assert!(said.is_empty(), "{said:?}");
        events.extend(heard);
    }
    assert!(
        events.iter().any(|event| event.name == "effects"
            && event.args == [serde_json::json!(true), serde_json::json!(42)]),
        "{events:?}"
    );
}

/// A resource that stops gives the keyboard and mouse its page had back to the players at once, even
/// if it gave them to its page in its last moment; started again, it may give them anew.
#[test]
fn a_resource_that_stops_gives_the_keyboard_back() {
    use romevi_session::packet::ToClient;
    let fixture = Fixture::new();
    fixture.resource(
        "menu",
        "scripts = ['server.lua']\nui_page = 'ui.html'\nfiles = ['ui.html']",
        "Resource.OnStopping(function(name)
            if name ~= 'menu' then return end
            for _, player in ipairs(Player.All()) do Nui.SetFocus(player, true) end
        end)
        Command.Register('open', function(player) Nui.SetFocus(player, true) end)",
    );
    std::fs::write(fixture.0.join("menu/ui.html"), "<!doctype html>").unwrap();
    fixture.resource("tools", "scripts = ['server.lua']", "");
    let mut host = fixture.host(&["menu", "tools"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let told = |host: &mut Host| {
        host.outgoing();
        romevi_session::packet::lines(&host.pull(1))
            .filter_map(|line| match ToClient::decode(line).unwrap() {
                ToClient::NuiFocus {
                    resource, focus, ..
                } => Some((resource, focus)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    told(&mut host);
    host.stop_one("tools").unwrap();
    assert!(told(&mut host).is_empty(), "it has no page");
    host.stop_one("menu").unwrap();
    assert_eq!(told(&mut host), [("menu".to_owned(), false)]);
    host.start_one("menu").unwrap();
    assert!(told(&mut host).is_empty());
}

#[test]
fn a_run_a_game_lacks_the_function_of_is_sent_again_once() {
    let fixture = Fixture::new();
    fixture.resource(
        "mode",
        "scripts = ['server.lua']",
        "
        local Effects = InGameFunction(function(accuracy) return accuracy end)
        Command.Register('go', function(player)
            Effects:Run(player, 1):Then(function(value)
                seen('done', true, value)
            end, function(why)
                seen('done', false, why)
            end)
        end)
        ",
    );
    let mut host = fixture.host(&["mode"]);
    host.players(vec![player(1)]);
    host.outgoing();
    host.pull(1);
    host.player_command(1, "/go");
    host.outgoing();
    let task = romevi_session::packet::lines(&host.pull(1))
        .find_map(
            |line| match romevi_session::packet::ToClient::decode(line).unwrap() {
                romevi_session::packet::ToClient::Run { task, .. } => Some(task),
                _ => None,
            },
        )
        .unwrap();
    let lost = format!(
        "{} (its definition was lost); restarting the resource sends it again",
        romevi_script::ingame::LOST
    );
    let fail = |host: &mut Host| {
        host.push(
            1,
            &romevi_session::packet::ToServer::Failed {
                task,
                error: lost.clone(),
            }
            .encode()
            .unwrap(),
        )
        .unwrap();
        let errors: Vec<String> = host.runtime.errors.drain(..).collect();
        host.outgoing();
        let packets = romevi_session::packet::lines(&host.pull(1))
            .map(|line| romevi_session::packet::ToClient::decode(line).unwrap())
            .collect::<Vec<_>>();
        (packets, errors)
    };
    // The first time: the definition, then the same run.
    let (again, errors) = fail(&mut host);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(
        matches!(
            again.as_slice(),
            [
                romevi_session::packet::ToClient::Define { .. },
                romevi_session::packet::ToClient::Run { task: same, .. },
            ] if *same == task
        ),
        "{again:?}"
    );
    // The second time it fails, and the script hears why.
    let (again, errors) = fail(&mut host);
    assert!(again.is_empty(), "{again:?}");
    assert!(
        errors
            .iter()
            .any(|error| error.contains(romevi_script::ingame::LOST)),
        "{errors:?}"
    );
    host.outgoing();
    assert!(
        seen_named(&mut host)
            .iter()
            .any(|(name, values)| name == "done" && values[0] == serde_json::json!(false))
    );
}

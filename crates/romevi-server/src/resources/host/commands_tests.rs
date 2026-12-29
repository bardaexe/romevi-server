// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands: who may run what, the aces resources change, and the answers players get.

use crate::resources::host::{Host, commands::logged};
use crate::resources::tests::{Fixture, grant, player, seen_named};
use romevi_script::ScriptPlayer;

#[test]
fn only_admins_run_restricted_commands_and_every_player_gets_an_answer() {
    let fixture = Fixture::new();
    fixture.resource(
        "tools",
        "scripts = ['server.lua']",
        "
        Command.Register('heal', function(player) seen('healed') end, { restricted = true })
        Command.Register('wave', function(player) seen('waved') end)
        Command.Register('whoami', function(player) seen('admin', player:IsAdmin()) end)
        Command.OnReply(function(player, text) seen('reply', text) end)",
    );
    let mut host = fixture.host(&["tools"]);
    // Player 2 is in group.admin, which may run every command (`group.admin command allow`).
    grant(&host, "add_principal player.2 group.admin");
    host.players(vec![
        player(1),
        ScriptPlayer {
            admin: true,
            ..player(2)
        },
    ]);
    let run = |host: &mut Host, id: u64, frame: &str| {
        host.queues.get_mut(&id).unwrap().clear();
        host.player_command(id, frame);
        host.player_command(id, "/whoami");
        host.outgoing();
        let mut heard = host.queues[&id]
            .iter()
            .map(|order| {
                let event = crate::heard::as_event(order);
                (event.name, event.args.first().cloned())
            })
            .collect::<Vec<_>>();
        heard.extend(
            seen_named(host)
                .into_iter()
                .map(|(name, values)| (name, values.first().cloned())),
        );
        heard
    };
    let player_one = run(&mut host, 1, "/heal");
    // The answer is the resources' to show: `Command.OnReply`.
    assert!(player_one.iter().any(|(name, _)| name == "reply"));
    assert!(!player_one.iter().any(|(name, _)| name == "healed"));
    assert!(player_one.contains(&("admin".into(), Some(serde_json::json!(false)))));
    assert!(
        run(&mut host, 1, "/wave")
            .iter()
            .any(|(name, _)| name == "waved")
    );
    let admin = run(&mut host, 2, "/heal");
    assert!(admin.iter().any(|(name, _)| name == "healed"));
    assert!(admin.contains(&("admin".into(), Some(serde_json::json!(true)))));
    // Kicking is an admin command too.
    assert!(
        run(&mut host, 1, "/kick 2 no")
            .iter()
            .any(|(name, _)| name == "reply")
    );
}

#[test]
fn resources_run_commands_and_change_aces_only_as_their_aces_allow() {
    let fixture = Fixture::new();
    fixture.resource(
        "oxlib",
        "scripts = ['server.lua']",
        "
        Command.Register('run', function(_, args, raw) Command.Run(raw:sub(5)) end)
        Command.Register('probe', function()
          seen('result', Player.Get(1):IsAllowed('vehicle.spawn'),
            Resource.IsAllowed('command.add_ace'), Permission.IsAllowed('group.admin', 'command.kick'),
            Permission.IsAllowed('builtin.everyone', 'command.kick'))
        end)",
    );
    fixture.resource(
        "tools",
        "scripts = ['server.lua']",
        "Command.Register('secret', function() seen('secret') end, { restricted = true })
         Command.Register('wave', function() seen('waved') end)
         Command.OnReply(function() seen('reply') end)",
    );
    let mut host = fixture.host(&["oxlib", "tools"]);
    host.players(vec![player(1)]);
    let allowed = |host: &Host, principal: &str, object: &str| {
        host.runtime
            .permissions()
            .read()
            .unwrap()
            .allowed(&[principal.to_owned()], object)
    };
    let events = |host: &mut Host| {
        host.outgoing();
        let mut names: Vec<_> = host.queues[&1]
            .iter()
            .map(|order| order.name().to_owned())
            .collect();
        host.queues.get_mut(&1).unwrap().clear();
        names.extend(seen_named(host).into_iter().map(|(name, _)| name));
        names
    };
    let check = |host: &mut Host| {
        host.console("probe").unwrap();
        host.outgoing();
        let result = seen_named(host)
            .into_iter()
            .find(|(name, _)| name == "result")
            .unwrap()
            .1;
        host.queues.get_mut(&1).unwrap().clear();
        result
    };
    events(&mut host);
    let no = serde_json::json!(false);
    let yes = serde_json::json!(true);
    assert_eq!(
        check(&mut host),
        [no.clone(), no.clone(), yes.clone(), no.clone()]
    );

    // Without `command.add_ace` a resource's add_ace is refused.
    host.console("run add_ace player.1 vehicle.spawn allow")
        .unwrap();
    events(&mut host);
    assert!(!allowed(&host, "player.1", "vehicle.spawn"));
    // server.toml's lines from the example: now it may.
    for object in ["add_ace", "remove_ace", "add_principal", "remove_principal"] {
        grant(
            &host,
            &format!("add_ace resource.oxlib command.{object} allow"),
        );
    }
    host.console("run add_ace player.1 vehicle.spawn allow")
        .unwrap();
    events(&mut host);
    assert!(allowed(&host, "player.1", "vehicle.spawn"));
    assert_eq!(
        check(&mut host),
        [yes.clone(), yes.clone(), yes.clone(), no.clone()]
    );
    host.console("run add_principal player.1 group.admin")
        .unwrap();
    events(&mut host);
    assert!(allowed(&host, "player.1", "command.kick"));
    host.console("run remove_principal player.1 group.admin")
        .unwrap();
    host.console("run remove_ace player.1 vehicle.spawn allow")
        .unwrap();
    events(&mut host);
    assert!(!allowed(&host, "player.1", "command.kick"));
    assert!(!allowed(&host, "player.1", "vehicle.spawn"));

    // A restricted command needs its ACE; an open one runs unless denied.
    host.console("run secret").unwrap();
    assert!(!events(&mut host).contains(&"secret".to_owned()));
    host.console("run wave").unwrap();
    assert!(events(&mut host).contains(&"waved".to_owned()));
    grant(&host, "add_ace resource.oxlib command.secret allow");
    host.console("run secret").unwrap();
    assert!(events(&mut host).contains(&"secret".to_owned()));
    grant(&host, "add_ace resource.oxlib command.wave deny");
    host.console("run wave").unwrap();
    assert!(!events(&mut host).contains(&"waved".to_owned()));
    // The server's own commands need theirs too.
    host.console("run stop tools").unwrap();
    events(&mut host);
    assert!(host.running_names().contains(&"tools".to_owned()));
    grant(&host, "add_ace resource.oxlib command.stop allow");
    host.console("run stop tools").unwrap();
    events(&mut host);
    assert_eq!(host.running_names(), ["oxlib"]);

    // A player's command: `command.<name>` decides, deny wins.
    let command = |host: &mut Host, line: &str| {
        host.player_command(1, line);
        events(host)
    };
    host.console("start tools").unwrap();
    events(&mut host);
    assert!(!command(&mut host, "/secret").contains(&"secret".to_owned()));
    grant(&host, "add_ace player.1 command.secret allow");
    assert!(command(&mut host, "/secret").contains(&"secret".to_owned()));
    grant(&host, "add_ace builtin.everyone command.secret deny");
    assert_eq!(command(&mut host, "/secret"), ["reply"]);
}

/// What a command's handler returns is the answer to the player who ran it: a chat resource
/// hears it in `Command.OnReply`, also when the handler waited first.
#[test]
fn what_a_command_returns_reaches_the_player_through_command_on_reply() {
    let fixture = Fixture::new();
    fixture.resource(
        "chat",
        "scripts = ['server.lua']",
        "Command.OnReply(function(player, text) seen('shown', player.Id, text) end)",
    );
    fixture.resource(
        "tools",
        "scripts = ['server.lua']",
        "Command.Register('hi', function(player) return 'hello ' .. player.Name end)
         Command.Register('slow', function(player) Thread.Wait(0) return player end)
         Command.Register('none', function() end)",
    );
    let mut host = fixture.host(&["chat", "tools"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let ran = |host: &mut Host, line: &str| {
        host.player_command(1, line);
        // The answer leaves the script on one pass and reaches the hook on the next.
        host.outgoing();
        host.outgoing();
        seen_named(host)
    };
    assert_eq!(
        ran(&mut host, "/hi"),
        [(
            "shown".to_owned(),
            vec![serde_json::json!(1), serde_json::json!("hello p1")]
        )]
    );
    assert!(ran(&mut host, "/none").is_empty());
    host.player_command(1, "/slow");
    host.outgoing();
    host.runtime.tick(
        std::time::Duration::from_secs(1),
        std::time::Duration::from_millis(100),
    );
    host.outgoing();
    host.outgoing();
    assert_eq!(
        seen_named(&mut host),
        [(
            "shown".to_owned(),
            vec![serde_json::json!(1), serde_json::json!("Player 1 (p1)")]
        )]
    );
}

/// A chat resource's server script runs what a player typed as that player, and hears the
/// answer to show it in its page: no script in the player's game is involved.
#[test]
fn a_server_script_runs_a_command_as_the_player_who_typed_it() {
    let fixture = Fixture::new();
    // What the player typed comes from the chat's page.
    fixture.resource(
        "chat",
        "scripts = ['server.lua']\nui_page = 'ui.html'\nfiles = ['ui.html']",
        "
        Nui.OnCallback('typed', function(player, data) return player:RunCommand(data.line) end)
        Command.OnReply(function(player, text) seen('shown', player.Id, text) end)",
    );
    std::fs::write(fixture.0.join("chat/ui.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "tools",
        "scripts = ['server.lua']",
        "Command.Register('secret', function(player) seen('secret', player.Id) end, { restricted = true })
         Command.Register('wave', function(player) seen('waved', player.Id) end)",
    );
    let mut host = fixture.host(&["chat", "tools"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let mut call = 0;
    let mut typed = |host: &mut Host, line: &str| {
        call += 1;
        let packet = romevi_session::packet::ToServer::NuiCallback {
            resource: "chat".into(),
            name: "typed".into(),
            id: call,
            body: serde_json::json!({ "line": line }),
        };
        host.push(1, &packet.encode().unwrap()).unwrap();
        // The command leaves the script on one pass and its effects on the next.
        host.outgoing();
        host.outgoing();
        let mut names: Vec<_> = host.queues[&1]
            .iter()
            .map(|order| order.name().to_owned())
            .collect();
        host.queues.get_mut(&1).unwrap().clear();
        names.extend(seen_named(host).into_iter().map(|(name, _)| name));
        names
    };
    // Unrestricted: the player's to run, and it runs with them as its player.
    assert_eq!(typed(&mut host, "/wave"), ["waved"]);
    // Restricted: the player's permissions decide, not the chat resource's.
    grant(&host, "add_ace resource.chat command allow");
    let refused = typed(&mut host, "secret");
    assert!(!refused.contains(&"secret".to_owned()), "{refused:?}");
    assert!(refused.contains(&"shown".to_owned()), "{refused:?}");
    grant(&host, "add_ace player.1 command.secret allow");
    assert!(typed(&mut host, "/secret").contains(&"secret".to_owned()));
}

#[test]
fn what_a_player_typed_is_one_plain_line_in_the_log() {
    assert_eq!(logged("/wave 3 hello"), "/wave 3 hello");
    let typed = "/wave\r\n12:00:00  admin\x1b[2J";
    assert_eq!(logged(typed), "/wave12:00:00  admin[2J");
    assert_eq!(logged(&"a".repeat(100_000)).len(), 256);
}

/// `restart_server` reaches the server only when an ACE allows the resource
/// `command.restart_server`, and never while one denies it.
#[test]
fn a_resource_restarts_the_server_only_when_its_aces_allow() {
    use crate::resources::host::WorldAction;
    let fixture = Fixture::new();
    fixture.resource(
        "oxlib",
        "scripts = ['server.lua']",
        "Command.Register('run', function(_, args, raw) Command.Run(raw:sub(5)) end)",
    );
    let mut host = fixture.host(&["oxlib"]);
    let asked = |host: &mut Host| {
        host.console("run restart_server").unwrap();
        host.outgoing()
            .into_iter()
            .filter_map(|action| match action {
                WorldAction::RestartServer(resource) => Some(resource),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(asked(&mut host).is_empty(), "not allowed yet");
    grant(&host, "add_ace resource.oxlib command allow");
    assert!(asked(&mut host).is_empty(), "all of command is not enough");
    grant(&host, "add_ace resource.oxlib command.restart_server allow");
    assert_eq!(asked(&mut host), ["oxlib"]);
    grant(&host, "add_ace resource.oxlib command.restart_server deny");
    assert!(asked(&mut host).is_empty(), "a deny wins");
}

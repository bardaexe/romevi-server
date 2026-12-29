// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own commands from a chat: who may run them, what they are answered, and what a
//! resource may pass on.
use super::Host;
use crate::resources::tests::{Fixture, grant, player, seen};
use std::sync::Arc;

/// A chat that passes on what players write, and shows what they are answered.
const CHAT: &str = "
    Command.Register('type', function(_, args, raw)
        Player.Get(tonumber(args[1])):RunCommand(table.concat(args, ' ', 2))
    end)
    Command.Register('keep', function() Command.Run('set api_key hunter2') end)
    Command.Register('status', function() return 'the status of the chat' end)
    Command.OnReply(function(player, text) seen(player.Id, text) end)";

struct Scene {
    host: Host,
    server: crate::Server,
    _fixture: Fixture,
}

impl Scene {
    fn new() -> Self {
        Self::with(CHAT)
    }

    /// A server whose chat is `chat`.
    fn with(chat: &str) -> Self {
        let fixture = Fixture::new();
        fixture.resource("chat", "scripts = ['server.lua']", chat);
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let mut host = Host::with_world(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["chat".into()],
            Some(Arc::downgrade(&server.shared)),
        )
        .unwrap();
        host.players(vec![player(1), player(2)]);
        Self {
            host,
            server,
            _fixture: fixture,
        }
    }

    /// What `who` and nobody else is answered to `line`.
    fn types(&mut self, who: u64, line: &str) -> Vec<String> {
        self.host.console(&format!("type {who} {line}")).unwrap();
        // The line leaves the script on one pass, the answer reaches the hook on the next.
        self.host.outgoing();
        self.host.outgoing();
        let answers = shown(&mut self.host);
        assert!(
            answers.iter().all(|(player, _)| *player == who),
            "{answers:?}"
        );
        answers.into_iter().map(|(_, text)| text).collect()
    }
}

/// Each answer shown, with the player it was shown to.
fn shown(host: &mut Host) -> Vec<(u64, String)> {
    seen(host)
        .into_iter()
        .map(|values| {
            let text = values[1].as_str().unwrap().to_owned();
            (values[0].as_u64().unwrap(), text)
        })
        .collect()
}

#[test]
fn a_permission_opens_one_command_to_one_player() {
    let mut scene = Scene::new();
    let refused = [super::NOT_PERMITTED.to_owned()];
    assert_eq!(scene.types(1, "sv_hostname Mine"), refused);
    grant(&scene.host, "add_ace player.1 command.sv_hostname allow");
    // The owner did not let the chat pass on the server's commands yet.
    assert!(scene.types(1, "sv_hostname Mine")[0].contains("may not pass on"));
    grant(&scene.host, "add_ace resource.chat console.chat allow");
    let answer = scene.types(1, "sv_hostname Mine");
    assert!(!answer.is_empty() && answer != refused, "{answer:?}");
    assert_eq!(scene.server.shared.name(), "Mine");
    assert_eq!(scene.types(1, "verbosity"), refused);
    assert_eq!(scene.types(2, "sv_hostname Theirs"), refused);
    assert_eq!(scene.server.shared.name(), "Mine");
}

#[test]
fn an_alias_needs_the_permission_of_its_command() {
    let mut scene = Scene::new();
    grant(&scene.host, "add_ace resource.chat console.chat allow");
    grant(&scene.host, "add_ace player.1 command allow");
    grant(&scene.host, "add_ace player.1 command.set deny");
    assert_eq!(
        scene.types(1, "sets greeting hello"),
        [super::NOT_PERMITTED]
    );
    assert!(
        !scene
            .server
            .shared
            .convars
            .read()
            .unwrap()
            .contains_key("greeting")
    );
    assert_ne!(scene.types(1, "resources"), [super::NOT_PERMITTED]);
}

#[test]
fn a_resource_s_own_command_keeps_its_name_in_the_chat() {
    let mut scene = Scene::new();
    assert_eq!(scene.types(2, "status"), ["the status of the chat"]);
}

#[test]
fn the_resources_commands_are_run_and_answered_here() {
    let mut scene = Scene::new();
    grant(&scene.host, "add_ace resource.chat console.chat allow");
    grant(&scene.host, "add_ace player.1 command.start allow");
    let answer = scene.types(1, "start nothing_like_this");
    assert!(answer.join(" ").contains("nothing_like_this"), "{answer:?}");
}

#[test]
fn the_password_is_not_taken_from_the_chat() {
    let mut scene = Scene::new();
    grant(&scene.host, "add_ace resource.chat console.chat allow");
    let answer = scene.types(1, "rcon seven lazy otters");
    assert!(answer[0].contains("change it"), "{answer:?}");
    assert!(!answer[0].contains("otters"));
    // Without a password set, nobody can sign in at all.
    assert!(scene.types(1, "rcon")[0].contains("no RCON password"));
    assert!(scene.types(1, "rcon out")[0].contains("not signed in"));
}

#[test]
fn a_secret_a_resource_sets_is_not_in_the_log() {
    let mut scene = Scene::new();
    let run = |scene: &mut Scene, allowed: &str| {
        let ((), heard) = crate::log::heard::listen(crate::log::Level::Trace, || {
            scene.host.console("keep").unwrap();
            scene.host.outgoing();
        });
        let said = format!("{:?}", heard.lines);
        assert!(said.contains(allowed), "{said}");
        assert!(!said.contains("hunter2"), "{said}");
    };
    run(&mut scene, "refused");
    grant(&scene.host, "add_ace resource.chat command.set allow");
    run(&mut scene, "chat ran set api_key");
}

#[test]
fn an_admin_needs_a_permission_of_its_own_for_what_changes_the_server() {
    let mut scene = Scene::new();
    grant(&scene.host, "add_ace resource.chat console.chat allow");
    grant(&scene.host, "add_principal player.1 group.admin");
    for command in crate::console::REGISTRY.commands() {
        // The chat has a `status` of its own.
        if crate::console::OPEN_TO_ADMINS.contains(&command.name) || command.name == "status" {
            continue;
        }
        for name in command.aliases.iter().chain([&command.name]) {
            let answer = scene.types(1, &format!("{name} x y"));
            let own = format!("command.{},", command.name);
            assert!(
                answer.len() == 1 && answer[0].contains(&own),
                "{name}: {answer:?}"
            );
        }
    }
    assert!(!scene.types(1, "resources")[0].contains("permission"));
    grant(&scene.host, "add_ace group.admin command.sv_hostname allow");
    scene.types(1, "sv_hostname Granted");
    assert_eq!(scene.server.shared.name(), "Granted");
    // A deny wins over the grant.
    grant(&scene.host, "add_ace player.1 command.sv_hostname deny");
    assert_eq!(scene.types(1, "sv_hostname No"), [super::NOT_PERMITTED]);
}

#[test]
fn what_controls_the_server_is_never_open_to_every_admin() {
    let open = crate::console::OPEN_TO_ADMINS;
    for name in open {
        assert_eq!(
            crate::console::builtin(name).map(|known| known.name),
            Some(*name)
        );
    }
    for name in [
        "quit",
        "restart_server",
        "backup",
        "database",
        "profiler",
        "exec",
        "set",
        "unset",
        "verbosity",
        "sv_hostname",
        "sv_maxclients",
        "admin",
        "add_ace",
        "remove_ace",
        "add_principal",
        "remove_principal",
        "start",
        "stop",
        "restart",
        "ensure",
        "refresh",
        "anticheat",
        "status",
        "reach",
        "relays",
    ] {
        assert!(
            crate::console::builtin(name).is_some() && !open.contains(&name),
            "{name}"
        );
    }
}

#[test]
fn a_script_is_told_what_the_chat_would_do() {
    const ASKS: &str = "
        Command.Register('may', function(_, args)
            local player = Player.Get(1)
            seen(player:IsAllowed(args[1]), Permission.IsAllowed('group.admin', args[1]),
                Permission.IsAllowed('resource.chat', args[1]))
        end)";
    let mut scene = Scene::with(&format!("{CHAT}\n{ASKS}"));
    grant(&scene.host, "add_principal player.1 group.admin");
    grant(&scene.host, "add_ace resource.chat command allow");
    let may = |scene: &mut Scene, object: &str| {
        scene.host.console(&format!("may {object}")).unwrap();
        scene.host.outgoing();
        seen(&mut scene.host).remove(0)
    };
    for guarded in ["command.quit", "command.sets", "command.add_ace"] {
        assert_eq!(may(&mut scene, guarded), [false, false, true], "{guarded}");
    }
    for open in ["command.kick", "command.of_a_resource"] {
        assert_eq!(may(&mut scene, open), [true, true, true], "{open}");
    }
    grant(&scene.host, "add_ace player.1 command.set allow");
    assert_eq!(may(&mut scene, "command.sets"), [true, false, true]);
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::commands::shown;
use super::*;
use crate::{
    app::catalog::State,
    log::{self, Level},
};
use romevi_script::ace;

#[test]
fn builtins_are_described_and_found_by_alias() {
    for b in builtins() {
        assert!(b.spec.check().is_ok(), "{}", b.name);
    }
    assert_eq!(builtin("/EXIT").map(|b| b.name), Some("quit"));
    assert_eq!(
        builtin("SV_MAXCLIENTS").map(|b| b.name),
        Some("sv_maxclients")
    );
    assert!(builtin("maxclients").is_none(), "the old name went");
    assert!(builtin("nothing").is_none());
    assert_eq!(
        builtin("kick").unwrap().spec.usage("kick"),
        "kick <player> [reason...]"
    );
}

/// `sv_maxclients` says the range server.toml takes, as a whole number: the editor's checks read
/// "N to M" from it.
#[test]
fn the_slots_say_their_range() {
    let spec = &builtin("sv_maxclients").unwrap().spec;
    let slots = &spec.params[0];
    assert_eq!(slots.kind, romevi_script::ParamKind::Integer);
    let range = format!(
        "{} to {};",
        crate::config::MIN_SLOTS,
        romevi_session::PLAYER_CEILING
    );
    let help = slots.help.as_deref().unwrap_or_default();
    assert!(help.starts_with(&range), "{help}");
}

/// The console against a real server: settings change live, resources stop and start, and
/// a resource's described command shows in the catalog.
#[test]
fn commands_change_a_running_server() {
    let root = std::env::temp_dir().join(format!("romevi-console-{}", std::process::id()));
    std::fs::create_dir_all(root.join("greeter")).unwrap();
    std::fs::create_dir_all(root.join("[extras]/waver")).unwrap();
    std::fs::write(root.join("[extras]/waver/manifest.toml"), "").unwrap();
    std::fs::write(
        root.join("greeter/manifest.toml"),
        "scripts = ['server.lua']",
    )
    .unwrap();
    std::fs::write(
        root.join("greeter/server.lua"),
        "Command.Register('greet', function(player, args, raw, options) end, \
         { help = 'Say hello', params = { { name = 'player', type = 'player' } }, \
           options = { { name = 'loud' } } })",
    )
    .unwrap();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 8,
        key: String::new(),
    })
    .unwrap();
    server
        .set_resource_list(
            root.clone(),
            root.join("framework.sqlite"),
            vec!["greeter".into()],
        )
        .unwrap();
    server.set_slot_limit(16);
    let shared = Arc::clone(&server.shared);
    let state = |name: &str| {
        shared
            .console
            .read()
            .unwrap()
            .resources
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.state.clone())
    };
    wait("the catalog lists the resource", &|| {
        state("greeter") == Some(State::Running)
    });
    let catalog = shared.console.read().unwrap().clone();
    let greet = catalog.commands.iter().find(|c| c.name == "greet").unwrap();
    assert_eq!(
        greet.spec.as_ref().unwrap().usage("greet"),
        "greet <player> [--loud]"
    );
    assert_eq!(
        spec_of(&shared, "greet").unwrap().1.help.as_deref(),
        Some("Say hello")
    );

    // Completion: commands, a resource's options, levels, running resources.
    use reedline::{Completer, Hinter};
    let mut complete = complete::Complete(Arc::downgrade(&shared));
    let values = |c: &mut complete::Complete, line: &str| {
        c.complete(line, line.len())
            .suggestions()
            .iter()
            .map(|s| s.value.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(values(&mut complete, "ki"), ["kick"]);
    assert_eq!(values(&mut complete, "gr"), ["greet"]);
    assert_eq!(values(&mut complete, "greet --"), ["--loud"]);
    assert_eq!(values(&mut complete, "verbosity d"), ["debug", "default"]);
    assert_eq!(values(&mut complete, "stop g"), ["greeter"]);
    assert!(
        values(&mut complete, "start g").is_empty(),
        "it already runs"
    );
    assert_eq!(values(&mut complete, "verbosity info pl"), ["player"]);
    // Categories complete for the resource commands, with how many resources they hold.
    assert_eq!(values(&mut complete, "ensure ["), ["[extras]"]);
    assert_eq!(values(&mut complete, "start w"), ["waver"]);
    let mut hint = editor::Hint {
        shared: Arc::downgrade(&shared),
        accept: String::new(),
    };
    let history = reedline::FileBackedHistory::new(10).unwrap();
    assert_eq!(hint.handle("sta", 3, &history, false, ""), "rt <resource>");
    assert_eq!(hint.complete_hint(), "rt", "→ takes only the name");
    assert_eq!(
        hint.handle("kick ", 5, &history, false, ""),
        "<player> [reason...]"
    );

    assert!(matches!(
        execute(&shared, "sv_maxclients 12"),
        Flow::Continue
    ));
    assert_eq!(shared.capacity.load(Ordering::Acquire), 12);
    execute(&shared, "sv_maxclients 99");
    assert_eq!(
        shared.capacity.load(Ordering::Acquire),
        12,
        "over the slots the portal's lease allows"
    );
    execute(&shared, "sv_hostname My  test server");
    assert_eq!(shared.name(), "My test server");
    execute(&shared, "set greeting hello world");
    assert_eq!(shared.convars.read().unwrap()["greeting"], "hello world");
    // The shared world's settings take on the console what they take in server.toml (a text or a
    // list of words takes any word, so it refuses nothing here).
    let any_word = |takes| {
        matches!(
            takes,
            crate::config::Takes::Text | crate::config::Takes::List { .. }
        )
    };
    for setting in REGISTRY
        .settings()
        .filter(|setting| setting.variable && !any_word(setting.takes))
    {
        let name = setting.name;
        let taken = match setting.takes {
            crate::config::Takes::Choice(words) => words[0].to_owned(),
            crate::config::Takes::Whole(lowest, ..) => lowest.max(1).to_string(),
            crate::config::Takes::Points { .. } => "1 2 3".to_owned(),
            _ => "1".to_owned(),
        };
        execute(&shared, &format!("set {name} {taken}"));
        assert_eq!(shared.convars.read().unwrap()[name], taken, "{name}");
        execute(&shared, &format!("set {name} 99999999999"));
        assert_eq!(
            shared.convars.read().unwrap()[name],
            taken,
            "{name} refused"
        );
        execute(&shared, &format!("unset {name}"));
    }
    execute(&shared, "set license_key nope");
    assert!(!shared.convars.read().unwrap().contains_key("license_key"));
    execute(&shared, "unset greeting");
    assert!(shared.convars.read().unwrap().is_empty());
    execute(&shared, "set voice_radius 30");
    assert_eq!(shared.voice_radius(), Some(30.0));
    execute(&shared, "set voice_radius 500");
    assert_eq!(shared.voice_radius(), Some(30.0));
    execute(&shared, "admin add someone-1");
    let member = |principal: &str| {
        shared
            .permissions
            .read()
            .unwrap()
            .member(&[principal.to_owned()], ace::ADMINS)
    };
    assert!(member("identifier.account:someone-1"));
    execute(&shared, "admin remove someone-1");
    assert!(!member("identifier.account:someone-1"));
    // ACEs and principals change live from the console.
    let allowed = |principal: &str, object: &str| {
        shared
            .permissions
            .read()
            .unwrap()
            .allowed(&[principal.to_owned()], object)
    };
    assert!(!allowed("resource.greeter", "command.add_ace"));
    execute(&shared, "add_ace resource.greeter command.add_ace allow");
    assert!(allowed("resource.greeter", "command.add_ace"));
    execute(&shared, "add_principal player.4 group.admin");
    assert!(
        allowed("player.4", "command.kick"),
        "group.admin may run commands"
    );
    execute(&shared, "remove_principal player.4 group.admin");
    assert!(!allowed("player.4", "command.kick"));
    execute(&shared, "add_ace group.admin command maybe");
    execute(&shared, "remove_ace resource.greeter command.add_ace allow");
    assert!(!allowed("resource.greeter", "command.add_ace"));
    assert_eq!(
        values(&mut complete, "add_ace group.admin command a"),
        ["allow"]
    );
    assert!(values(&mut complete, "add_principal x ").contains(&"group.admin".to_owned()));
    execute(&shared, "verbosity warn resource");
    assert_eq!(log::topic_levels(), [("resource", Level::Warn)]);
    execute(&shared, "verbosity default resource");
    assert!(log::topic_levels().is_empty());

    execute(&shared, "stop greeter");
    wait("stop stops it", &|| {
        state("greeter") == Some(State::Stopped)
    });
    execute(&shared, "start greeter");
    wait("start starts it", &|| {
        state("greeter") == Some(State::Running)
    });
    execute(&shared, "ensure [extras]");
    wait("a category starts what is inside", &|| {
        state("waver") == Some(State::Running)
    });
    exec_applies_a_file(&server, &root);
    assert!(matches!(execute(&shared, "exit"), Flow::Quit));
    assert!(
        server
            .handle()
            .stop_resources(std::time::Duration::from_secs(3))
    );
    assert_eq!(state("greeter"), Some(State::Stopped));
    drop(server);
    let _ = std::fs::remove_dir_all(&root);
}

/// `exec` applies what counts at once in a file of the server's folder, and the files it
/// includes; `waver` is stopped and `greeter` runs.
fn exec_applies_a_file(server: &crate::Server, root: &std::path::Path) {
    let shared = &server.shared;
    server.set_config_directory(root.to_path_buf());
    let state = |name: &str| {
        let catalog = shared.console.read().unwrap();
        let found = catalog.resources.iter().find(|r| r.name == name);
        found.map(|resource| resource.state.clone())
    };
    let value = |name: &str| shared.convars.read().unwrap().get(name).cloned();
    let allowed = |principal: &str, object: &str| {
        let permissions = shared.permissions.read().unwrap();
        permissions.allowed(&[principal.to_owned()], object)
    };
    std::fs::write(
        root.join("live.toml"),
        "include = [\"more.toml\"]\n[server]\nname = \"Live\"\nmax_players = 6\n\
         [variables]\nmotd = \"hello world\"\n[voice]\nradius = 25\n[visibility]\nrays = 700\n\
         [network]\nlisten = \"0.0.0.0:1\"\nupnp = true\n[resources]\nstart = [\"greeter\", \"waver\"]\n\
         [permissions.group.mod]\nallow = [\"command.kick\"]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("more.toml"),
        "[permissions.group.mod]\nmembers = [\"player.7\"]\n",
    )
    .unwrap();
    execute(shared, "stop waver");
    wait("waver stops", &|| state("waver") == Some(State::Stopped));
    assert!(matches!(execute(shared, "exec live.toml"), Flow::Continue));
    assert_eq!(shared.name(), "Live");
    assert_eq!(shared.capacity.load(Ordering::Acquire), 6);
    assert_eq!(shared.voice_radius(), Some(25.0));
    assert_eq!(value("motd").as_deref(), Some("hello world"));
    assert_eq!(value("visibility_rays").as_deref(), Some("700"));
    assert_eq!(value("sv_upnp"), None, "read when the server starts only");
    assert!(allowed("player.7", "command.kick"));
    wait("a stopped resource of the list starts", &|| {
        state("waver") == Some(State::Running)
    });
    assert_eq!(state("greeter"), Some(State::Running));

    // A file with a problem changes nothing, and secrets are hidden whatever their name.
    std::fs::write(
        root.join("wrong.toml"),
        "[server]\nname = \"Wrong\"\nnme = 1\n",
    )
    .unwrap();
    execute(shared, "exec wrong.toml");
    assert_eq!(shared.name(), "Live");
    std::fs::write(
        root.join("secrets.toml"),
        "[server]\nlicense_key = \"romevi_sk_x\"\n[variables]\nwebhook = \"hidden\"\n",
    )
    .unwrap();
    execute(shared, "exec secrets.toml");
    assert_eq!(value("webhook").as_deref(), Some("hidden"));
    assert_eq!(value("license_key"), None);
    assert_eq!(shown(shared, "webhook", "hidden"), HIDDEN);
    assert_eq!(shown(shared, "mysql_connection_string", "x"), HIDDEN);
    assert_eq!(shown(shared, "api_KEY", "x"), HIDDEN);
    assert_eq!(shown(shared, "greeting", "hi"), "hi");

    // Only files of the server's folder.
    let outside = root.with_file_name(format!("romevi-outside-{}.toml", std::process::id()));
    std::fs::write(&outside, "[variables]\nescaped = true\n").unwrap();
    let name = outside.file_name().unwrap().to_str().unwrap();
    execute(shared, &format!("exec ../{name}"));
    std::fs::remove_file(&outside).unwrap();
    assert_eq!(value("escaped"), None);
    execute(shared, "exec missing.toml");
}

/// What the console shows in place of a secret.
const HIDDEN: &str = "•••••• (hidden)";

/// Waits until `check` holds.
fn wait(what: &str, check: &dyn Fn() -> bool) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !check() {
        assert!(std::time::Instant::now() < until, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// `restart_server` hands the restart to the program once; a resource is refused in the first
/// minute, and a server that cannot start itself again says so. The clock is passed in.
#[test]
fn restart_server_starts_the_program_again_once() {
    use crate::app::restart::{Asker, RESOURCE_RESTART_AFTER};
    use std::time::Duration;
    let bind = || {
        crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap()
    };
    assert!(builtin("restart_server").unwrap().spec.params.is_empty());
    let alone = bind();
    let refused = alone
        .shared
        .restart_program(Asker::Console, alone.shared.started);
    assert!(refused.unwrap_err().contains("cannot start itself again"));

    let server = bind();
    let (told, heard) = std::sync::mpsc::channel();
    server.restart_with(Arc::new(move |why: &str| {
        let _ = told.send(why.to_owned());
    }));
    let shared = Arc::clone(&server.shared);
    let early = shared.started + Duration::from_secs(59);
    assert!(
        shared
            .restart_program(Asker::Resource("shops"), early)
            .is_err()
    );
    assert!(heard.try_recv().is_err(), "nothing restarted");
    execute(&shared, "restart_server");
    assert_eq!(heard.recv().unwrap(), "restart asked on the console");
    let later = shared.started + RESOURCE_RESTART_AFTER;
    let again = shared.restart_program(Asker::Resource("shops"), later);
    assert!(again.unwrap_err().contains("already"));
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{host::Host, storage};
use romevi_script::{Runtime, ScriptPlayer};
use romevi_session::{
    Error,
    resource::{self, Event},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

/// Makes each fixture's folder its own within this process; the process id across processes.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A folder of resources for one test, removed when the fixture is dropped.
pub(super) struct Fixture(pub(super) PathBuf);

impl Fixture {
    /// A new, empty folder under the system's temporary folder.
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-resources-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    /// The resource `name`: its `manifest.lua`, and its `server.lua`, which starts with
    /// [`SEEN`] on the script's first line.
    pub(super) fn resource(&self, name: &str, manifest: &str, server: &str) {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.lua"), manifest).unwrap();
        std::fs::write(folder.join("server.lua"), format!("{SEEN}{server}")).unwrap();
    }

    /// A host on this folder, without a server, with `starts` started.
    pub(super) fn host(&self, starts: &[&str]) -> Host {
        Host::with_starts(
            self.0.clone(),
            self.0.join("framework.sqlite"),
            starts.iter().map(|name| (*name).to_owned()).collect(),
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("{} was not removed: {error}", self.0.display());
        }
    }
}
/// A permission line, as server.cfg would apply it.
fn grant(host: &Host, line: &str) {
    host.runtime
        .permissions()
        .write()
        .unwrap()
        .apply(&romevi_script::ace::Change::parse(line).unwrap().unwrap())
        .unwrap();
}

/// The first line of the tests' scripts: `seen(...)` reports values to the test, as one printed
/// line of JSON that [`seen`] takes back. A `nil` among them is `null`. It ends without a line
/// break, so the script's own lines keep their numbers.
pub(super) const SEEN: &str = "local function seen(...) local parts = {} for i = 1, select('#', ...) do \
    local value = select(i, ...) parts[i] = value == nil and 'null' or Json.Encode(value) end \
    print('seen [' .. table.concat(parts, ',') .. ']') end ";

/// What the resources reported with `seen` since the last call, each as its values, in order.
pub(super) fn seen(host: &mut Host) -> Vec<Vec<serde_json::Value>> {
    let mut found = Vec::new();
    host.printed
        .retain(|(_, message)| match message.strip_prefix("seen ") {
            Some(json) => {
                found.push(serde_json::from_str(json).expect("seen reports JSON"));
                false
            }
            None => true,
        });
    found
}

/// What the resources reported with `seen` since the last call, by the first value (a name).
pub(super) fn seen_named(host: &mut Host) -> Vec<(String, Vec<serde_json::Value>)> {
    seen(host)
        .into_iter()
        .map(|mut values| {
            let name = values.remove(0).as_str().expect("a name first").to_owned();
            (name, values)
        })
        .collect()
}

pub(super) fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([0.0, 0.0, 10.0]),
        admin: false,
        account: None,
        dead: Some(false),
        health: Some(200.0),
    }
}

#[test]
fn a_broken_resource_is_flagged_and_left_out_while_the_rest_run() {
    let fixture = Fixture::new();
    fixture.resource(
        "good",
        "script 'server.lua'",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource("bad_manifest", "script 'server.lua'; this is not lua", "");
    fixture.resource(
        "bad_script",
        "script 'server.lua'",
        "error('broken on start')",
    );
    fixture.resource(
        "needs_bad",
        "dependency 'bad_script'; script 'server.lua'",
        "",
    );
    fixture.resource(
        "needs_good",
        "dependency 'good'; script 'server.lua'",
        "assert(Resource.Import('good').ready())",
    );
    let starts = [
        "good",
        "bad_manifest",
        "missing_folder",
        "bad_script",
        "needs_bad",
        "needs_good",
    ];
    let mut host = fixture.host(&starts);
    assert_eq!(host.runtime.names(), ["good", "needs_good"]);
    assert_eq!(
        host.bundles
            .iter()
            .map(|b| b.info.name.as_str())
            .collect::<Vec<_>>(),
        ["good", "needs_good"]
    );
    let mut failed: Vec<_> = host.failed.iter().map(|(name, _)| name.as_str()).collect();
    failed.sort_unstable();
    assert_eq!(
        failed,
        ["bad_manifest", "bad_script", "missing_folder", "needs_bad"]
    );
    // Players are never offered a resource that did not start.
    assert!(matches!(
        host.frame(1, "UI bad_script"),
        Err(Error::Resource)
    ));
    // Refreshing keeps the same outcome rather than failing.
    host.console("refresh").unwrap();
    assert_eq!(host.runtime.names(), ["good", "needs_good"]);
}

#[test]
fn a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms() {
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "script 'server.lua'",
        "
        Player.OnJoining(function(player) player:Spawn(Vector3(1.0, 2.0, 10.0), 90.0) end)
        Player.OnSpawned(function(player) seen('welcome', player.Id) end)
        Command.Register('later', function(player) player:Despawn() end)",
    );
    let mut host = fixture.host(&["spawner"]);
    host.players(vec![player(1)]);
    let names = |host: &Host| {
        host.queues[&1]
            .iter()
            .map(|event| event.name.clone())
            .collect::<Vec<_>>()
    };
    // Hidden until confirmed; the game is told where, with a one-time token, once it is in
    // free roam: not while its story still runs.
    assert!(
        host.outgoing()
            .iter()
            .any(|action| matches!(action, super::host::WorldAction::Despawn(1)))
    );
    assert!(!names(&host).contains(&"romevi:spawn".to_owned()));
    host.in_world(1, true);
    host.in_world(1, true);
    assert_eq!(
        names(&host)
            .iter()
            .filter(|name| *name == "romevi:spawn")
            .count(),
        1,
        "sent once"
    );
    let spawn = host.queues[&1]
        .iter()
        .find(|event| event.name == "romevi:spawn")
        .cloned()
        .expect("spawn sent");
    // 90 degrees, which the game takes in radians.
    let heading = spawn.args[0]["heading"].as_f64().unwrap();
    assert_eq!(spawn.args[0]["x"].as_f64(), Some(1.0));
    assert!(
        (heading - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "{heading}"
    );
    let answer = |token: serde_json::Value| {
        Event::new("romevi:spawned", vec![token])
            .unwrap()
            .request()
            .unwrap()
    };
    assert!(matches!(
        host.frame(1, &answer(serde_json::json!("not-the-token"))),
        Err(Error::Resource)
    ));
    assert_eq!(host.frame(1, &answer(spawn.args[1].clone())).unwrap(), "OK");
    let prepared = host
        .outgoing()
        .into_iter()
        .find_map(|action| match action {
            super::host::WorldAction::Enter {
                player: 1,
                prepared,
                ..
            } => Some(prepared),
            _ => None,
        })
        .expect("enter the world");
    host.entered(1, &prepared);
    host.outgoing();
    assert!(
        names(&host).ends_with(&["romevi:playerSpawned".to_owned()]),
        "{:?}",
        names(&host)
    );
    assert_eq!(
        seen(&mut host),
        [vec![serde_json::json!("welcome"), serde_json::json!(1)]]
    );
    // A resource can take the player out again.
    host.player_command(1, "/later");
    assert!(
        host.outgoing()
            .iter()
            .any(|action| matches!(action, super::host::WorldAction::Despawn(1)))
    );
    assert!(matches!(
        host.frame(1, &answer(spawn.args[1].clone())),
        Err(Error::Resource)
    ));
}

#[test]
fn only_admins_run_restricted_commands_and_every_player_gets_an_answer() {
    let fixture = Fixture::new();
    fixture.resource(
        "tools",
        "script 'server.lua'",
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
            .map(|event| (event.name.clone(), event.args.first().cloned()))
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
fn the_presence_resources_set_is_handed_to_the_leases_per_player() {
    let fixture = Fixture::new();
    fixture.resource(
        "presence",
        "script 'server.lua'",
        r#"
        Discord.SetDefaultPresence({ state = "In the city" })
        Player.OnJoining(function(player)
            Discord.SetPresence(player, { details = "Just arrived" })
        end)
        "#,
    );
    let mut host = fixture.host(&["presence"]);
    host.players(vec![player(1), player(2)]);
    host.outgoing();
    let presence = host.presence();
    assert_eq!(
        presence.get(&1),
        Some(&serde_json::json!({ "details": "Just arrived", "state": "In the city" }))
    );
    assert_eq!(presence.len(), 2);
    // A player who left is no longer handed anything; one who stays keeps theirs.
    host.players(vec![player(1)]);
    host.outgoing();
    assert_eq!(host.presence().keys().copied().collect::<Vec<_>>(), [1]);
    // The resource stopped: nothing is left.
    host.console("stop presence").unwrap();
    host.outgoing();
    assert!(host.presence().is_empty());
}

#[test]
fn a_resource_that_does_not_start_says_what_is_wrong_and_where() {
    let fixture = Fixture::new();
    fixture.resource(
        "bad_script",
        "script 'server.lua'",
        "\nlocal x = nil\nx.y = 1",
    );
    fixture.resource("bad_syntax", "script 'server.lua'", "function(");
    fixture.resource("missing_file", "script 'nope.lua'", "");
    fixture.resource(
        "web_page",
        "description 'a page'\nfiles {\n  'html/index.html'\n}",
        "",
    );
    fixture.resource("needs_web", "dependency 'web_page'", "");
    fixture.resource("loop_a", "dependency 'loop_b'", "");
    fixture.resource("loop_b", "dependency 'loop_a'", "");
    std::fs::create_dir_all(fixture.0.join("no_manifest")).unwrap();
    std::fs::write(fixture.0.join("no_manifest/server.lua"), "print('hi')").unwrap();
    let host = fixture.host(&[
        "bad_script",
        "bad_syntax",
        "missing_file",
        "web_page",
        "needs_web",
        "loop_a",
        "no_manifest",
        "absent",
        "Upper",
    ]);
    let why = |name: &str| {
        host.failed
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, why)| why.clone())
            .unwrap_or_else(|| panic!("{name} did not fail: {:?}", host.failed))
    };
    assert_eq!(
        why("bad_script"),
        "server.lua line 3: attempt to index a nil value (local 'x')"
    );
    assert_eq!(
        why("bad_syntax"),
        "server.lua line 1: this is not valid Lua: <name> expected near '('"
    );
    assert_eq!(
        why("missing_file"),
        format!(
            "`scripts` names nope.lua, which does not exist in {}",
            fixture.0.join("missing_file").display()
        )
    );
    assert!(
        why("web_page").starts_with(
            "manifest.lua:2: in `files`, `html/index.html` is not a .lua, .json or .txt file"
        ),
        "{}",
        why("web_page")
    );
    assert!(
        why("needs_web")
            .starts_with("it depends on `web_page`, which did not load: manifest.lua:2:"),
        "{}",
        why("needs_web")
    );
    assert!(
        why("loop_a").contains("cycle (loop_a → loop_b → loop_a)"),
        "{}",
        why("loop_a")
    );
    assert!(
        why("no_manifest").ends_with("has no manifest.lua; every resource needs one, listing its scripts (scripts { 'server.lua' })"),
        "{}",
        why("no_manifest")
    );
    assert_eq!(
        why("absent"),
        format!(
            "there is no folder called `absent` in {} (nor in a [category] folder inside it)",
            fixture.0.display()
        )
    );
    assert!(why("Upper").contains("has capital letters"));
    for (_, why) in &host.failed {
        assert!(!why.contains("invalid session message"), "{why}");
    }
}

#[test]
fn category_folders_hold_resources_and_start_together() {
    let fixture = Fixture::new();
    fixture.resource("[core]/alpha", "script 'server.lua'", "");
    fixture.resource("[core]/beta", "dependency 'gamma'; script 'server.lua'", "");
    fixture.resource("[core]/[deep]/gamma", "script 'server.lua'", "");
    fixture.resource("[gameplay]/delta", "script 'server.lua'", "");
    fixture.resource("top", "dependency 'delta'; script 'server.lua'", "");
    // A name is its folder's name, wherever the folder is.
    let mut host = fixture.host(&["[core]", "top", "[nothing]"]);
    assert_eq!(
        host.runtime.names(),
        ["alpha", "beta", "delta", "gamma", "top"]
    );
    assert_eq!(
        host.failed,
        [(
            "[nothing]".to_owned(),
            format!(
                "there is no category folder called `[nothing]` in {} (categories are folders \
                 whose name is in brackets, such as resources/[core])",
                fixture.0.display()
            )
        )]
    );
    let (states, categories) = host.states();
    assert_eq!(categories, ["[core]", "[deep]", "[gameplay]"]);
    assert_eq!(
        states
            .iter()
            .find(|s| s.name == "gamma")
            .and_then(|s| s.category.as_deref()),
        Some("[core]/[deep]")
    );

    // The console runs a category's resources together, dependants stopped first.
    host.console("stop [core]").unwrap();
    assert_eq!(host.runtime.names(), ["delta", "top"]);
    assert!(host.console("stop [core]").is_err(), "nothing runs");
    host.console("start [deep]").unwrap();
    assert_eq!(host.runtime.names(), ["delta", "gamma", "top"]);
    host.console("ensure [core]").unwrap();
    assert_eq!(
        host.runtime.names(),
        ["alpha", "beta", "delta", "gamma", "top"]
    );
    host.console("restart [core]").unwrap();
    assert_eq!(host.runtime.names().len(), 5);
    // delta is needed by top, which is outside [gameplay]: it says so and stays.
    let error = host.console("stop [gameplay]").unwrap_err().to_string();
    assert!(error.contains("1 of 1 did not stop"), "{error}");
    assert!(host.running_names().contains(&"delta".to_owned()));
    assert!(
        host.console("start [nothing]")
            .unwrap_err()
            .to_string()
            .contains("there is no category folder called [nothing]")
    );
    // A single resource inside a category starts by its name.
    host.console("stop beta").unwrap();
    host.console("start beta").unwrap();
}

#[test]
fn two_folders_of_one_name_are_refused_naming_both() {
    let fixture = Fixture::new();
    fixture.resource("[a]/twin", "script 'server.lua'", "");
    fixture.resource("[b]/[c]/twin", "script 'server.lua'", "");
    fixture.resource("[b]/single", "script 'server.lua'", "");
    let host = fixture.host(&["twin", "[b]"]);
    assert_eq!(host.runtime.names(), ["single"]);
    let why = &host.failed.iter().find(|(n, _)| n == "twin").unwrap().1;
    assert_eq!(
        why,
        &format!(
            "2 folders are called `twin`: {} and {}; a resource is named after its folder, so \
             rename all but one",
            fixture.0.join("[a]").join("twin").display(),
            fixture.0.join("[b]").join("[c]").join("twin").display()
        )
    );
}

#[test]
fn resources_run_commands_and_change_aces_only_as_their_aces_allow() {
    let fixture = Fixture::new();
    fixture.resource(
        "oxlib",
        "script 'server.lua'",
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
        "script 'server.lua'",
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
        let mut names: Vec<_> = host.queues[&1].iter().map(|e| e.name.clone()).collect();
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
    // server.cfg's lines from the example: now it may.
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

/// A resource's scripts, run in the order `scripts` lists them, and its data files are the
/// server's own: players are offered a resource's name and version, never a file of it.
#[test]
fn a_resource_s_scripts_and_files_stay_on_the_server() {
    let fixture = Fixture::new();
    fixture.resource(
        "native",
        "scripts { 'shared.lua', 'server.lua' }\nfile 'data.json'",
        "assert(Shared == 1 and Resource.LoadFile('data.json') == '{}')",
    );
    std::fs::write(fixture.0.join("native/shared.lua"), "Shared = 1").unwrap();
    std::fs::write(fixture.0.join("native/data.json"), "{}").unwrap();
    let mut host = fixture.host(&["native"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(host.running_names(), ["native"]);
    assert!(
        host.frame(1, "RESOURCES")
            .unwrap()
            .starts_with("RESOURCES 1 native:")
    );
    assert!(matches!(
        host.frame(1, "UI native").as_deref(),
        Ok("UI 0 -")
    ));
    for gone in ["FILES native", "FETCH native shared.lua 0"] {
        assert!(
            matches!(host.frame(1, gone), Err(Error::BadFrame)),
            "{gone}"
        );
    }
}

/// What a command's handler returns is the answer to the player who ran it: a chat resource
/// hears it in `Command.OnReply`, also when the handler waited first.
#[test]
fn what_a_command_returns_reaches_the_player_through_command_on_reply() {
    let fixture = Fixture::new();
    fixture.resource(
        "chat",
        "script 'server.lua'",
        "Command.OnReply(function(player, text) seen('shown', player.Id, text) end)",
    );
    fixture.resource(
        "tools",
        "script 'server.lua'",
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
        "script 'server.lua'\nui_page 'ui.html'\nfiles { 'ui.html' }",
        "
        Nui.OnCallback('typed', function(player, data) return player:RunCommand(data.line) end)
        Command.OnReply(function(player, text) seen('shown', player.Id, text) end)",
    );
    std::fs::write(fixture.0.join("chat/ui.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "tools",
        "script 'server.lua'",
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
        let mut names: Vec<_> = host.queues[&1].iter().map(|e| e.name.clone()).collect();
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

/// A player who held Escape took the focus back from a page: the resource whose page it was hears
/// it, a resource without a page does not, and a game cannot make the hook run past the rate.
#[test]
fn a_focus_taken_back_reaches_the_resource_whose_page_it_was() {
    let fixture = Fixture::new();
    fixture.resource(
        "menu",
        "script 'server.lua'\nui_page 'ui.html'\nfiles { 'ui.html' }",
        "Nui.OnFocusLost(function(player) seen('lost', player.Id) end)",
    );
    std::fs::write(fixture.0.join("menu/ui.html"), "<!doctype html>").unwrap();
    fixture.resource(
        "tools",
        "script 'server.lua'",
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
            let name = romevi_session::natives::table()
                .by_hash(hash)
                .map(|n| n.name);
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
                ToClient::Define { resource, function } => game.define(&resource, &function),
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
fn a_resource_s_rules_carry_its_name_and_a_stopping_one_s_are_not_taken() {
    use romevi_script::Blast;
    let fixture = Fixture::new();
    fixture.resource(
        "arena",
        "script 'server.lua'",
        "
        Fight.AddSafeZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
        World.SetFireAllowed(false)
        Resource.OnStopping(function(name)
            if name == Resource.Name then
                Fight.AddSafeZone('late', Vector3(1.0, 2.0, 3.0), 25.0)
                World.SetFireAllowed(false)
                World.CreateExplosion(Vector3(1.0, 2.0, 3.0), 2, { scale = 1.0 })
            end
        end)",
    );
    let mut host = fixture.host(&["arena"]);
    let owners = |actions: Vec<super::host::WorldAction>| -> Vec<(String, &'static str)> {
        actions
            .into_iter()
            .filter_map(|action| match action {
                super::host::WorldAction::Fight(owner, _) => Some((owner, "fight")),
                super::host::WorldAction::Blast(owner, blast) => Some((
                    owner,
                    match blast {
                        Blast::Explode { .. } => "explode",
                        _ => "blast rule",
                    },
                )),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        owners(host.outgoing()),
        [
            ("arena".to_owned(), "fight"),
            ("arena".to_owned(), "blast rule")
        ]
    );
    host.console("stop arena").unwrap();
    // Its rules went with it (`Hub::resource_stopped`); what its stop handler set is not
    // taken, but an order is.
    assert_eq!(owners(host.outgoing()), [("arena".to_owned(), "explode")]);
}

#[test]
fn resources_set_fight_rules_and_hear_of_damage_and_deaths() {
    let fixture = Fixture::new();
    fixture.resource(
        "arena",
        "script 'server.lua'",
        "
        -- Run once the players are here: a team is a player's.
        Command.Register('rules', function()
            Fight.SetWeaponDamage('WEAPONSPEC_TEST', 40)
            Fight.SetWeaponDamage(0x63701876, nil)
            Fight.SetFriendlyFire(false)
            Player.Get(1):SetTeam('blue')
            Fight.AddSafeZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
            Fight.RemoveSafeZone('old')
            assert(not pcall(Fight.AddSafeZone, 'bad', Vector3(0, 0, 0), -1))
            assert(not pcall(Fight.SetWeaponDamage, 1, 5000))
        end)
        Player.OnDamaged(function(player, hit)
            seen('hurt', hit.attacker.Id, hit.damage, player:GetHealth())
        end)
        Player.OnDied(function(player, death)
            seen('died', death.killer.Id)
        end)",
    );
    let mut host = fixture.host(&["arena"]);
    host.players(vec![player(1), player(2)]);
    host.console("rules").unwrap();
    let rules: Vec<romevi_script::FightRule> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            super::host::WorldAction::Fight(_, rule) => Some(rule),
            _ => None,
        })
        .collect();
    use romevi_script::FightRule;
    assert_eq!(
        rules,
        [
            FightRule::WeaponDamage {
                weapon: romevi_session::natives::joaat("WEAPONSPEC_TEST"),
                damage: Some(40.0)
            },
            FightRule::WeaponDamage {
                weapon: 0x6370_1876,
                damage: None
            },
            FightRule::FriendlyFire { enabled: false },
            FightRule::Team {
                player: 1,
                team: Some("blue".into())
            },
            FightRule::SafeZone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            FightRule::SafeZone {
                name: "old".into(),
                center: [0.0; 3],
                radius: None
            },
        ]
    );
    // What the referee tells resources reaches their handlers.
    host.lifecycle(
        &Event::new(
            "romevi:playerDamaged",
            vec![serde_json::json!({"attacker": 2, "weapon": 1, "damage": 50.0, "health": 150.0, "bone": 0})],
        )
        .unwrap(),
        1,
    );
    host.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![serde_json::json!({"killer": 2, "weapon": 1})],
        )
        .unwrap(),
        1,
    );
    host.outgoing();
    let sent = seen_named(&mut host);
    assert_eq!(
        sent,
        [
            (
                "hurt".to_owned(),
                vec![
                    serde_json::json!(2),
                    serde_json::json!(50.0),
                    serde_json::json!(200.0)
                ]
            ),
            ("died".to_owned(), vec![serde_json::json!(2)]),
        ]
    );
}

#[test]
fn resources_set_blast_rules_make_explosions_and_fires_and_hear_of_them() {
    let fixture = Fixture::new();
    fixture.resource(
        "range",
        "script 'server.lua'",
        "
        -- Run once the players are here: an owner, and who is set alight, are players.
        Command.Register('rules', function()
            World.SetExplosionAllowed(21, false)
            World.SetExplosionAllowed('all', true)
            World.SetExplosionDamage(0, 80, 6)
            World.SetExplosionDamage(0, nil)
            World.SetProjectileAllowed('WEAPONSPEC_TEST', false)
            World.SetProjectileAllowed(0x9C7767FE, true)
            World.SetFireAllowed(false)
            World.AddNoBlastZone('spawn', Vector3(1.0, 2.0, 3.0), 25.0)
            World.RemoveNoBlastZone('old')
            World.CreateExplosion(Vector3(10.0, 20.0, 30.0), 4)
            World.CreateExplosion(Vector3(10.0, 20.0, 30.0), 7, { scale = 0.5, owner = Player.Get(2) })
            World.StartFire(Vector3(5.0, 6.0, 7.0), Player.Get(1))
            Player.Get(2):SetOnFire()
            assert(not pcall(World.SetExplosionAllowed, -1, true))
            assert(not pcall(World.SetExplosionDamage, 'all', 10))
            assert(not pcall(World.SetExplosionDamage, 0, 5000))
            assert(not pcall(World.AddNoBlastZone, 'bad', Vector3(0, 0, 0), -1))
            assert(not pcall(World.CreateExplosion, Vector3(0/0, 0, 0), 4))
            assert(not pcall(World.CreateExplosion, Vector3(0, 0, 0), 4, { scale = 10 }))
            assert(not pcall(World.StartFire, Vector3(1e9, 0, 0)))
        end)
        World.OnExplosion(function(e)
            seen('boom', e.type, e.position.x, e.owner.Id, e.projectile)
        end)
        World.OnProjectile(function(player, p)
            seen('launched', p.weapon, p.velocity.x)
        end)
        World.OnFire(function(f)
            seen('burning', f.player.Id)
        end)
        Player.OnDamaged(function(player, hit)
            seen('hurt', hit.cause, hit.attacker)
        end)",
    );
    let mut host = fixture.host(&["range"]);
    host.players(vec![player(1), player(2)]);
    // Who is set alight is in the world.
    super::players::spawned(&host.book, 2);
    host.console("rules").unwrap();
    let blasts: Vec<romevi_script::Blast> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            super::host::WorldAction::Blast(_, blast) => Some(blast),
            _ => None,
        })
        .collect();
    use romevi_script::Blast;
    assert_eq!(
        blasts,
        [
            Blast::ExplosionAllowed {
                kind: Some(21),
                allowed: false
            },
            Blast::ExplosionAllowed {
                kind: None,
                allowed: true
            },
            Blast::ExplosionDamage {
                kind: 0,
                damage: Some(80.0),
                radius: Some(6.0)
            },
            Blast::ExplosionDamage {
                kind: 0,
                damage: None,
                radius: None
            },
            Blast::ProjectileAllowed {
                weapon: Some(romevi_session::natives::joaat("WEAPONSPEC_TEST")),
                allowed: false
            },
            Blast::ProjectileAllowed {
                weapon: Some(0x9C77_67FE),
                allowed: true
            },
            Blast::FireAllowed { allowed: false },
            Blast::Zone {
                name: "spawn".into(),
                center: [1.0, 2.0, 3.0],
                radius: Some(25.0)
            },
            Blast::Zone {
                name: "old".into(),
                center: [0.0; 3],
                radius: None
            },
            Blast::Explode {
                at: [10.0, 20.0, 30.0],
                kind: 4,
                scale: 1.0,
                owner: None
            },
            Blast::Explode {
                at: [10.0, 20.0, 30.0],
                kind: 7,
                scale: 0.5,
                owner: Some(2)
            },
            Blast::Ignite {
                at: [5.0, 6.0, 7.0],
                owner: Some(1),
                player: None
            },
            Blast::Ignite {
                at: [0.0; 3],
                owner: None,
                player: Some(2)
            },
        ]
    );
    // What the blast referee tells resources reaches their handlers.
    let tell = |host: &mut Host, name: &str, body: serde_json::Value| {
        host.lifecycle(&Event::new(name, vec![body]).unwrap(), 1);
    };
    tell(
        &mut host,
        "romevi:explosion",
        serde_json::json!({"type": 4, "x": 16.5, "y": 0.0, "z": 0.0, "scale": 1.0,
            "owner": 1, "weapon": 0, "projectile": true, "vehicle": null}),
    );
    tell(
        &mut host,
        "romevi:projectile",
        serde_json::json!({"id": 3, "weapon": 7, "x": 0.0, "y": 0.0, "z": 1.0,
            "vx": 40.0, "vy": 0.0, "vz": 0.0}),
    );
    tell(
        &mut host,
        "romevi:fire",
        serde_json::json!({"x": 0.0, "y": 0.0, "z": 0.0, "owner": null, "player": 2,
            "vehicle": null, "weapon": 0}),
    );
    tell(
        &mut host,
        "romevi:playerDamaged",
        serde_json::json!({"attacker": null, "weapon": 0, "damage": 10.0, "health": 190.0,
            "bone": 0, "cause": "fire"}),
    );
    host.outgoing();
    let sent = seen_named(&mut host);
    use serde_json::json;
    assert_eq!(
        sent,
        [
            (
                "boom".to_owned(),
                vec![json!(4), json!(16.5), json!(1), json!(true)]
            ),
            ("launched".to_owned(), vec![json!(7), json!(40.0)]),
            ("burning".to_owned(), vec![json!(2)]),
            ("hurt".to_owned(), vec![json!("fire"), json!(null)]),
        ]
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// The fight example (`examples/resources/[examples]/arena`) starts as it is: it sets its rules,
/// puts each player on a team and spawns them, and brings the dead back.
#[test]
fn the_arena_example_sets_its_rules_and_spawns_teams() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let mut host = Host::with_starts(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["arena".into()],
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.players(vec![player(1), player(2)]);
    let actions = host.outgoing();
    // Its blast rules: no explosion, launch or fire at either spawn, weaker grenades, no tear
    // gas.
    use romevi_script::Blast;
    let blasts: Vec<&Blast> = actions
        .iter()
        .filter_map(|action| match action {
            super::host::WorldAction::Blast(_, blast) => Some(blast),
            _ => None,
        })
        .collect();
    assert_eq!(
        blasts
            .iter()
            .filter(|blast| matches!(
                blast,
                Blast::Zone {
                    radius: Some(_),
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(blasts.contains(&&Blast::ExplosionDamage {
        kind: 0,
        damage: Some(80.0),
        radius: Some(6.0)
    }));
    assert!(blasts.contains(&&Blast::ExplosionAllowed {
        kind: Some(21),
        allowed: false
    }));
    let rules: Vec<&romevi_script::FightRule> = actions
        .iter()
        .filter_map(|action| match action {
            super::host::WorldAction::Fight(_, rule) => Some(rule),
            _ => None,
        })
        .collect();
    use romevi_script::FightRule;
    assert!(rules.contains(&&FightRule::FriendlyFire { enabled: false }));
    assert_eq!(
        rules
            .iter()
            .filter(|rule| matches!(rule, FightRule::SafeZone { .. }))
            .count(),
        2
    );
    // One on each team.
    let teams: Vec<_> = rules
        .iter()
        .filter_map(|rule| match rule {
            FightRule::Team { team, .. } => team.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(teams.len(), 2);
    assert_ne!(teams[0], teams[1]);
    // Their spawns go to their games once these are in free roam.
    for id in [1, 2] {
        host.in_world(id, true);
    }
    for id in [1, 2] {
        assert!(
            host.queues[&id]
                .iter()
                .any(|event| event.name == "romevi:spawn")
        );
    }
    // A death is answered with a respawn, after the wait.
    host.queues.get_mut(&1).unwrap().clear();
    host.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![serde_json::json!({"killer": 2, "weapon": 0})],
        )
        .unwrap(),
        1,
    );
    host.runtime.tick(
        std::time::Duration::from_secs(60),
        std::time::Duration::from_millis(5),
    );
    host.outgoing();
    assert!(
        host.queues[&1]
            .iter()
            .any(|event| event.name == "romevi:spawn")
    );
    // Two minutes in, an air strike: a rocket of nobody's in the middle of the arena.
    host.runtime.tick(
        std::time::Duration::from_secs(121),
        std::time::Duration::from_millis(5),
    );
    let strikes: Vec<Blast> = host
        .outgoing()
        .into_iter()
        .filter_map(|action| match action {
            super::host::WorldAction::Blast(_, blast @ Blast::Explode { .. }) => Some(blast),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            strikes.as_slice(),
            [Blast::Explode { kind: 4, owner: None, at, .. }]
                if (at[0] + 990.0).abs() <= 30.0 && (at[1] + 2690.0).abs() <= 30.0
        ),
        "{strikes:?}"
    );
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

#[test]
fn resources_create_read_change_seat_and_delete_vehicles() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "garage",
        "script 'server.lua'",
        r#"
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0), 90.0)
        assert(car.Id >= 1048576)
        assert(car:Exists() and Entity.Get(car.Id + 1) == nil)
        assert(car.Kind == 'vehicle' and car.Model == 0x1234)
        local at = car:GetPosition()
        assert(at.x == 10.0 and at.y == 20.0 and at.z == 1.0)
        assert(math.abs(car:GetHeading() - 90.0) < 0.01)
        assert(car:GetSimulator() == nil)
        assert(car:GetCreator() == 'garage')
        assert(not car:IsFromStreets() and Entity.Get(1) == nil)
        assert(not car:IsLocked())
        car:SetLocked(true)
        assert(car:IsLocked())
        car:SetPosition(Vector3(1.0, 2.0, 3.0))
        assert(car:GetPosition().x == 1.0)
        car:SetEngineHealth(250.0)
        assert(car:GetEngineHealth() == 250.0)
        car:SetLifetime('forever')
        assert(not pcall(car.SetLifetime, car, 'never'))
        assert(car:GetOccupant(-1) == nil)
        -- A model by its name is its 64-bit key; a 32-bit name hash is no model key.
        local airbus = Vehicle.Create('airbus', Vector3(30.0, 20.0, 1.0))
        assert(airbus.Model == Hash.Model('airbus'))
        assert(airbus.Model == 0xEEBAE6AD3830E800)
        assert(Vehicle.Create(Hash.Model('airbus'), Vector3(40.0, 20.0, 1.0)).Model == Hash.Model('airbus'))
        assert(Vehicle.Create(Hash.Of('airbus'), Vector3(50.0, 20.0, 1.0)).Model ~= Hash.Model('airbus'))
        assert(not pcall(Vehicle.Create, '', Vector3(0.0, 0.0, 0.0)))
        assert(not pcall(Vehicle.Create, {}, Vector3(0.0, 0.0, 0.0)))
        for _, other in ipairs(Vehicle.All()) do
            if other ~= car then other:Delete() end
        end
        local all = Vehicle.All()
        assert(#all == 1 and all[1] == car)
        car:Destroy()
        assert(car:IsDestroyed() and car:GetEngineHealth() == -4000.0)
        assert(not pcall(Vehicle.Create, 0, Vector3(0.0, 0.0, 0.0)))
        Vehicle.OnEntering(function(vehicle, player, seat)
            if seat == -1 then return false end
        end)
        "#,
    );
    // A player is who asks for a seat.
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["garage".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let runtime = &mut host.runtime;
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let car = server.shared.vehicles()[0];
    let pending = |seat| crate::world::vehicles::Pending::Seat {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        entity: car,
        seat,
    };
    let mut hooks = super::entity_api::EntityHooks::default();
    for (seat, refused) in [(-1, true), (0, false)] {
        let pending = pending(seat);
        let allowed = hooks.asked(runtime, Some(&server.shared), &pending.event(), 1);
        assert_eq!(!allowed, refused);
    }
    assert!(server.shared.delete_entity(car));
    assert!(server.shared.vehicles().is_empty());
}

/// The routing bucket calls: a resource's entity moved to a bucket, the bucket's settings, and
/// deleting it (its entities leave the world); bucket 0 refused where it follows the server.
#[test]
fn resources_open_set_and_delete_routing_buckets() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "instances",
        "script 'server.lua'",
        r#"
        -- Nobody is here: no player to move, and every bucket is 0's.
        assert(Player.Get(1) == nil and #Bucket.Get(3):GetPlayers() == 0)
        assert(not pcall(Bucket.Get, -1))
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        assert(car:GetBucket() == Bucket.Get(0))
        assert(not pcall(car.SetBucket, car, -1))
        car:SetBucket(7)
        local seven = Bucket.Get(7)
        assert(car:GetBucket() == seven and seven.Id == 7)
        local open = Bucket.All()
        assert(#open == 2 and open[1].Id == 0 and open[2] == seven)
        assert(#seven:GetPlayers() == 0)
        seven:SetPopulationEnabled(false)
        seven:SetEntityLockdown('strict')
        seven:SetEntityLockdown('relaxed')
        assert(not pcall(seven.SetEntityLockdown, seven, 'locked'))
        -- Its own time and weather; bucket 0 follows the server's.
        seven:SetTime(6, 30)
        seven:SetTimeFrozen(true)
        local hour, minute = seven:GetTime()
        assert(hour == 6 and minute == 30)
        assert(not pcall(seven.SetTime, seven, 24, 0))
        seven:SetWeather(Hash.Of('CLEAR'))
        assert(seven:GetWeather() == Hash.Of('CLEAR'))
        local zero = Bucket.Get(0)
        assert(zero:GetWeather() == nil)
        assert(not pcall(zero.SetTime, zero, 6, 0))
        assert(not pcall(zero.SetWeather, zero, 1))
        assert(not pcall(zero.SetTimeFrozen, zero, true))
        -- Closed: its entities leave the world; bucket 0 is never closed.
        assert(seven:Close() == true)
        assert(not car:Exists())
        assert(seven:Close() == false)
        assert(not pcall(zero.Close, zero))
        assert(#Bucket.All() == 1)
        "#,
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["instances".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert!(server.shared.vehicles().is_empty());
}

/// Resources keep models out of the shared streets: by model (`Streets.SetModelAllowed`), and
/// by refusing in `Streets.OnProposed`, which names the model, the kind and the place. A model
/// refused by model is not put to the handlers; a stopped resource's refusals go with it.
#[test]
fn resources_refuse_street_entities_by_model_and_by_event() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "tidy",
        "script 'server.lua'",
        r#"
        Streets.SetModelAllowed(0x1111, false)
        Streets.SetModelAllowed(0x2222, false)
        Streets.SetModelAllowed(0x2222, true)
        assert(not pcall(Streets.SetModelAllowed, 0, false))
        -- By name or by key, the same model.
        Streets.SetModelAllowed('airbus', false)
        Streets.SetModelAllowed('bogan', false)
        Streets.SetModelAllowed(Hash.Model('bogan'), true)
        Streets.OnProposed(function(player, proposal)
            assert(proposal.kind == 'ped' or proposal.kind == 'vehicle')
            assert(proposal.position.z ~= nil)
            -- A car says whether it is parked; someone in a car names the seat.
            if proposal.kind == 'vehicle' then
                assert(proposal.parked == (proposal.model == 0x5555))
                assert(proposal.seat == nil)
            else
                assert(proposal.parked == nil)
                assert(proposal.seat == (proposal.model == 0x4444 and 2 or nil))
            end
            if proposal.model == 0x3333 and proposal.position.x > 100.0 then return false end
        end)
        "#,
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["tidy".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert!(host.street_heard());
    assert!(server.shared.street_model_refused(0x1111));
    assert!(!server.shared.street_model_refused(0x2222));
    let key = romevi_session::natives::model_key;
    assert!(server.shared.street_model_refused(key("airbus")));
    assert!(!server.shared.street_model_refused(key("bogan")));
    let ambient = |reference: u32, model: u64, x: f32| romevi_session::packet::Ambient {
        reference,
        kind: romevi_session::entity::Kind::Ped.code(),
        model,
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    };
    let asked = crate::world::streets::Asked {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        proposals: vec![
            ambient(1, 0x1111, 0.0),
            ambient(2, 0x2222, 0.0),
            ambient(3, 0x3333, 50.0),
            ambient(4, 0x3333, 150.0),
            romevi_session::packet::Ambient {
                kind: romevi_session::entity::Kind::Vehicle.code(),
                flags: romevi_session::entity::status::PARKED,
                ..ambient(5, 0x5555, 20.0)
            },
            romevi_session::packet::Ambient {
                kind: romevi_session::entity::Kind::Vehicle.code(),
                ..ambient(6, 0x6666, 30.0)
            },
            romevi_session::packet::Ambient {
                seat: Some((6, 2)),
                ..ambient(7, 0x4444, 30.0)
            },
        ],
    };
    host.players(vec![player(1)]);
    let events = server.shared.world(|world| world.street_events(&asked));
    assert_eq!(
        events.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        [2, 3, 4, 5, 6, 7],
        "a model refused already is not asked about"
    );
    let cancelled: Vec<u32> = events
        .iter()
        .filter(|(_, event)| host.street(event, 1))
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(cancelled, [4]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
    assert!(!server.shared.street_model_refused(0x1111));
    assert!(!host.street_heard());
}

/// The vehicles example (`examples/resources/[examples]/valet`) starts as it is: the cars it
/// parked come back, and it refuses what its rules refuse.
#[test]
fn the_valet_example_brings_parked_cars_back_and_keeps_its_rules() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let database = fixture.0.join("framework.sqlite");
    // What an earlier run saved with /park.
    storage::open(&database)
        .unwrap()
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO resource_kvp VALUES ('valet', 'parked', ?1)",
            [r#"[{"model":4660,"x":100.0,"y":200.0,"z":30.0,"heading":90.0,"locked":true}]"#],
        )
        .unwrap();
    let mut host = Host::with_world(
        examples,
        database,
        vec!["valet".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let cars = server.shared.vehicles();
    assert_eq!(cars.len(), 1);
    let parked = server
        .shared
        .with_entity(cars[0], |car| {
            (car.model, car.position(), car.locked, car.orphan)
        })
        .unwrap();
    assert_eq!(
        parked,
        (
            4660,
            [100.0, 200.0, 30.0],
            true,
            crate::world::entities::Orphan::Keep
        )
    );
    let event = |name: &str, body: serde_json::Value| Event::new(name, vec![body]).unwrap();
    // The server's events reach the resource's hooks as the server hands them out.
    host.players(vec![player(1), player(2)]);
    let mut hooks = super::entity_api::EntityHooks::default();
    let shared = Some(&*server.shared);
    // No cars brought in at the spawn; elsewhere they are.
    let proposed = |x: f64| {
        event(
            "romevi:vehicleProposed",
            serde_json::json!({"model": 1, "position": [x, -2730.0, 20.0], "heading": 0.0}),
        )
    };
    assert!(!hooks.asked(&mut host.runtime, shared, &proposed(-1020.0), 1));
    assert!(hooks.asked(&mut host.runtime, shared, &proposed(0.0), 1));
    // A locked car opens for its owner only.
    let car = cars[0].get();
    hooks.told(
        &mut host.runtime,
        shared,
        &event(
            "romevi:entityCreated",
            serde_json::json!({"entity": car, "kind": "vehicle", "model": 1, "creator": 1}),
        ),
        1,
    );
    let entering = event(
        "romevi:enteringVehicle",
        serde_json::json!({"vehicle": car, "seat": -1}),
    );
    assert!(!hooks.asked(&mut host.runtime, shared, &entering, 2));
    assert!(hooks.asked(&mut host.runtime, shared, &entering, 1));
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
}

/// The ped and object functions (phase 4): peds made, changed, tasked and grouped; props,
/// doors and pickups; limits; what a resource made leaves with it.
#[test]
fn resources_create_and_command_peds_and_objects() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("resource_ped_limit".into(), "2".into());
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "guards",
        "script 'server.lua'",
        r#"
        local guard = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0), 45.0)
        assert(guard.Id >= 1048576 and guard.Kind == 'ped')
        assert(guard.Model == 0x1234 and guard:GetPosition().x == 10.0)
        assert(guard:GetHealth() == 200 and guard:GetMaxHealth() == 200)
        guard:SetMaxHealth(300)
        guard:SetHealth(250)
        assert(guard:GetHealth() == 250 and guard:GetMaxHealth() == 300)
        guard:SetArmour(40)
        assert(guard:GetArmour() == 40)
        guard:GiveWeapon(-1716589765)
        assert(guard:GetWeapon() == 2578377531)
        guard:SetInvincible(true)
        assert(guard:IsInvincible())
        local group = RelationshipGroup.Create('GUARDS')
        assert(group.Hash == Hash.Of('GUARDS'))
        guard:SetGroup(group)
        assert(guard:GetGroup() == group)
        local players = RelationshipGroup.Create('PLAYER')
        group:SetFeeling(players, 'hate')
        assert(group:GetFeeling(players) == 'hate')
        assert(not pcall(group.SetFeeling, group, group, 'love'))
        group:ClearFeeling(players)
        assert(group:GetFeeling(players) == nil)
        guard:GoTo(Vector3(15.0, 20.0, 1.0), 2.0)
        local task, number, ended = guard:GetTask()
        assert(task == 'goTo' and number == 1 and not ended)
        guard:Wander()
        guard:Attack(3)
        guard:PlayAnimation('amb@world', 'idle', { flags = 1 })
        assert(select(2, guard:GetTask()) == 4)
        assert(not pcall(guard.Attack, guard, guard), 'not itself')
        local car = Vehicle.Create(0x99, Vector3(10.0, 25.0, 1.0))
        guard:EnterVehicle(car, -1)
        assert(car:GetOccupant(-1) == guard)
        local driver = Ped.CreateInVehicle('s_m_x_aa_airlineattendant_00', car, 0)
        assert(car:GetOccupant(0) == driver)
        assert(driver.Model == Hash.Model('s_m_x_aa_airlineattendant_00'))
        -- Two peds is this resource's limit.
        assert(not pcall(Ped.Create, 0x1234, Vector3(0.0, 0.0, 0.0), 0.0))
        guard:LeaveVehicle()
        assert(car:GetOccupant(-1) == nil)
        local peds = Ped.All()
        assert(#peds == 2)
        -- The game's second flag set (its animation task's AI flags), after the first.
        driver:PlayAnimation('amb@world', 'idle', { duration = 2000, flags = 1, aiFlags = 1 })
        driver:SetHealth(0)
        assert(driver:IsDead())

        local crate = Object.Create('prop_am_barrier_rope_01c', Vector3(1.0, 2.0, 3.0))
        assert(crate.Kind == 'object' and not crate:IsFrozen())
        assert(crate.Model == 0x0CEE2D4BBA4C2556)
        crate:SetFrozen(true)
        assert(crate:IsFrozen())
        assert(Door.Get('compound_gate') == nil)
        local door = Door.Add('compound_gate', 0x66, Vector3(4.0, 5.0, 6.0))
        assert(Door.Get('compound_gate') == door and not door:IsLocked())
        door:SetLocked(true)
        assert(door:IsLocked())
        assert(not pcall(door.SetLocked, door, 7), 'locked or not')
        -- Added again, it is the same door somewhere else, unlocked.
        assert(Door.Add('compound_gate', 0x66, Vector3(4.0, 5.0, 7.0)) == door)
        assert(not door:IsLocked())
        assert(not pcall(Door.Add, '', 0x66, Vector3(4.0, 5.0, 6.0)), 'a door has a name')
        local pickup = Pickup.Create(0x77, Vector3(7.0, 8.0, 9.0), 30000)
        assert(pickup:IsAvailable() and Pickup.Get(crate.Id) == nil)
        assert(not pcall(Pickup.Create, 0x77, Vector3(0.0, 0.0, 0.0), -1))
        -- A door is the map's, not an object of the resource's.
        assert(#Object.All() == 2 and #Door.All() == 1)
        local kept = Vehicle.Create(0x99, Vector3(30.0, 25.0, 1.0))
        kept:SetLifetime('forever')
        "#,
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["guards".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let shared = &server.shared;
    assert_eq!(
        shared.entities_of(romevi_session::entity::Kind::Ped).len(),
        2
    );
    let animations: Vec<_> = shared
        .entities_of(romevi_session::entity::Kind::Ped)
        .into_iter()
        .filter_map(|id| shared.with_entity(id, |e| e.ped().cloned()).flatten())
        .filter_map(|ped| match ped.task {
            romevi_session::entity::Task::Animation {
                flags,
                duration,
                ai_flags,
                ..
            } => Some((flags, duration, ai_flags)),
            _ => None,
        })
        .collect();
    assert_eq!(animations, [(1, 2000, 1)]);
    let group = romevi_session::natives::joaat("GUARDS");
    let relations = shared.world(|world| world.relations.clone());
    assert_eq!(
        relations.groups.get(&group).map(String::as_str),
        Some("GUARDS")
    );
    // The resource stops: everything it made goes but what it keeps by its orphan mode.
    shared.resource_stopped("guards");
    assert!(
        shared
            .entities_of(romevi_session::entity::Kind::Ped)
            .is_empty()
    );
    assert!(
        shared
            .entities_of(romevi_session::entity::Kind::Object)
            .is_empty()
    );
    let kept = shared.vehicles();
    assert_eq!(kept.len(), 1, "the vehicle it keeps stays");
    assert_eq!(shared.with_entity(kept[0], |e| e.position()[0]), Some(30.0));
}

/// A player's health set by a resource is the server's word, ordered to their game as damage
/// is. (Their weapon and armour: `players_are_spawned_moved_armed_and_heard_spawning`.)
#[test]
fn a_player_s_health_set_by_a_resource_is_ordered_to_their_game_as_damage() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    let (member, _) = shared
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id;
    shared.request(&member, "LOADED 0 free-roam").unwrap();
    let pose = romevi_session::Transform::new([1.0, 2.0, 3.0], 0.0)
        .unwrap()
        .with_combat(Some(romevi_session::Combat {
            weapon: 0x1B06_D571,
            health: 150,
            max_health: 200,
            aim: None,
        }))
        .unwrap();
    let sync = romevi_session::state::Sync {
        epoch: 0,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose)),
        reports: Vec::new(),
    }
    .encode(None);
    shared
        .sync(
            &crate::app::Requester {
                id,
                connection: member.connection,
            },
            &sync,
        )
        .unwrap();
    let (stream, orders) = std::sync::mpsc::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    fixture.resource(
        "mode",
        "script 'server.lua'",
        "Command.Register('heal', function(_, args)
            seen('heal', Player.Get(tonumber(args[1])):SetHealth(120))
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["mode".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(vec![player(id.get())]);
    super::players::spawned(&host.book, id.get());
    host.console(&format!("heal {}", id.get())).unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [vec![
            serde_json::json!("heal"),
            serde_json::json!(true),
            serde_json::Value::Null
        ]]
    );
    let ordered: Vec<Event> = orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            super::Outgoing::Events(tokens) => tokens,
            super::Outgoing::Packets(_) | super::Outgoing::World => Vec::new(),
        })
        .map(|token| Event::parse(&token).unwrap())
        .collect();
    assert_eq!(
        ordered
            .iter()
            .find(|event| event.name == crate::world::fights::DAMAGE)
            .map(|event| event.args[0]["health"].clone()),
        Some(serde_json::json!(120.0))
    );
}

/// The compound example (`examples/resources/[examples]/compound`) starts as it is: guards on
/// patrol in their group, the door locked, pickups refused while a guard stands.
#[test]
fn the_compound_example_guards_its_door_and_pickups() {
    use romevi_session::entity::{Kind, Role, Task, object_flag};
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["compound".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let shared = &server.shared;
    let guards = shared.entities_of(Kind::Ped);
    assert_eq!(guards.len(), 3);
    let group = romevi_session::natives::joaat("COMPOUND_GUARDS");
    for guard in &guards {
        let detail = shared
            .with_entity(*guard, |e| e.ped().cloned())
            .flatten()
            .unwrap();
        assert_eq!(detail.group, group);
        assert_eq!(
            detail.weapon,
            romevi_session::natives::joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT")
        );
        assert!(matches!(detail.task, Task::GoTo { .. }));
    }
    let objects = shared.entities_of(Kind::Object);
    let roles: Vec<(Role, u8)> = objects
        .iter()
        .filter_map(|id| shared.with_entity(*id, |e| e.object().copied()).flatten())
        .map(|object| (object.role, object.flags & object_flag::LOCKED))
        .collect();
    assert_eq!(
        roles
            .iter()
            .filter(|(role, _)| *role == Role::Pickup)
            .count(),
        2
    );
    assert!(roles.contains(&(Role::Door, object_flag::LOCKED)));
    let pickup = objects
        .iter()
        .copied()
        .find(|id| {
            shared
                .with_entity(*id, |e| e.object().is_some_and(|o| o.role == Role::Pickup))
                .unwrap_or(false)
        })
        .unwrap();
    let picking = crate::world::vehicles::Pending::Pickup {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        entity: pickup,
        model: 0,
    };
    // The server's events reach the resource's hooks as the server hands them out.
    host.players(vec![player(1)]);
    let mut hooks = super::entity_api::EntityHooks::default();
    assert!(
        !hooks.asked(&mut host.runtime, Some(shared), &picking.event(), 1),
        "nothing is taken while a guard stands"
    );
    // A guard at the end of its walk goes back.
    let event = |name: &str, body: serde_json::Value| Event::new(name, vec![body]).unwrap();
    let before = shared
        .with_entity(guards[0], |e| e.ped().map(|p| p.task_number))
        .flatten();
    hooks.told(
        &mut host.runtime,
        Some(shared),
        &event(
            "romevi:pedTaskEnded",
            serde_json::json!({"ped": guards[0].get(), "task": "goTo", "number": 1}),
        ),
        0,
    );
    let after = shared
        .with_entity(guards[0], |e| e.ped().map(|p| p.task_number))
        .flatten();
    assert_eq!(after, before.map(|n| n + 1));
    // The last guard down opens the door.
    for guard in &guards {
        hooks.told(
            &mut host.runtime,
            Some(shared),
            &event(
                "romevi:pedDied",
                serde_json::json!({"ped": guard.get(), "killer": null, "weapon": 0}),
            ),
            0,
        );
    }
    let door = objects
        .iter()
        .copied()
        .find(|id| {
            shared
                .with_entity(*id, |e| e.object().is_some_and(|o| o.role == Role::Door))
                .unwrap_or(false)
        })
        .unwrap();
    let locked = shared
        .with_entity(door, |e| e.object().map(|o| o.flags & object_flag::LOCKED))
        .flatten();
    assert_eq!(locked, Some(0));
    assert!(hooks.asked(&mut host.runtime, Some(shared), &picking.event(), 1));
}

/// One frame of a player's game against `host`: what waits for it is taken (events by name,
/// packets into `game`), the game runs a frame, and its answers go back. What the resources and
/// the game said, for the test to read.
fn game_frame(
    host: &mut Host,
    game: &mut romevi_script::ingame::Runner,
    at: u64,
) -> (Vec<Event>, Vec<String>) {
    use romevi_session::packet::{Keys, ToClient, ToServer};
    let mut said: Vec<String> = host.runtime.errors.drain(..).collect();
    host.outgoing();
    let mut events: Vec<Event> = host
        .queues
        .get_mut(&1)
        .map(|queue| queue.drain(..).collect())
        .unwrap_or_default();
    // What the scripts reported, as events of their name.
    events.extend(
        seen_named(host)
            .into_iter()
            .map(|(name, values)| Event::new(&name, values).unwrap()),
    );
    for line in romevi_session::packet::lines(&host.pull(1)) {
        match ToClient::decode(line).unwrap() {
            ToClient::Define { resource, function } => game.define(&resource, &function),
            ToClient::Forget { resource } => game.forget(&resource),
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
            ToClient::Cancel { resource, task } => game.cancel(&resource, task),
            _ => {}
        }
    }
    game.frame(
        std::time::Duration::from_millis(at),
        Keys::default(),
        std::time::Duration::from_millis(50),
    );
    let turn = game.take();
    said.extend(turn.errors.iter().map(|error| format!("game: {error}")));
    let answers: Vec<u8> = turn
        .packets
        .iter()
        .map(|answer: &ToServer| answer.encode().unwrap())
        .collect::<Vec<_>>()
        .join(&b'\n');
    if !answers.is_empty() {
        host.push(1, &answers).unwrap();
    }
    said.extend(host.runtime.errors.drain(..));
    (events, said)
}

#[test]
fn after_a_refresh_a_connected_player_s_game_has_the_in_game_functions_before_their_runs() {
    let fixture = Fixture::new();
    fixture.resource(
        "mode",
        "script 'server.lua'",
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
    // The spawn is answered, and the server confirms it: `romevi:playerSpawned` runs Effects.
    let spawn_and_confirm = |host: &mut Host, events: &[Event]| {
        let spawn = events
            .iter()
            .find(|event| event.name == "romevi:spawn")
            .expect("a spawn is ordered");
        let answer = Event::new("romevi:spawned", vec![spawn.args[1].clone()])
            .unwrap()
            .request()
            .unwrap();
        assert_eq!(host.frame(1, &answer).unwrap(), "OK");
        let prepared = host
            .outgoing()
            .into_iter()
            .find_map(|action| match action {
                super::host::WorldAction::Enter { prepared, .. } => Some(prepared),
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

#[test]
fn a_run_a_game_lacks_the_function_of_is_sent_again_once() {
    let fixture = Fixture::new();
    fixture.resource(
        "mode",
        "script 'server.lua'",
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

#[test]
fn dependencies_start_first_cycles_fail_and_files_stay_on_the_server() {
    let fixture = Fixture::new();
    fixture.resource(
        "base",
        "script 'server.lua'",
        "Resource.Export('ready', function() return true end)",
    );
    fixture.resource(
        "consumer",
        "dependency 'base'; script 'server.lua'",
        "assert(Resource.Import('base').ready())",
    );
    let mut host = fixture.host(&["consumer"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    let names = |host: &Host| {
        host.bundles
            .iter()
            .map(|bundle| bundle.info.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&host), ["base", "consumer"]);
    let listed = host.frame(1, "RESOURCES").unwrap();
    assert!(listed.starts_with("RESOURCES 2 base:"), "{listed}");
    for gone in ["FILES base", "FETCH base server.lua 0"] {
        assert!(
            matches!(host.frame(1, gone), Err(Error::BadFrame)),
            "{gone}"
        );
    }
    let refused = host.console("stop base").unwrap_err().to_string();
    assert_eq!(refused, "consumer depends on base; stop it first");
    host.console("restart consumer").unwrap();
    assert_eq!(host.running_names(), ["base", "consumer"]);
    drop(host);

    // Each depends on the other now: neither loads.
    fixture.resource("base", "dependency 'consumer'; script 'server.lua'", "");
    let host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("again.sqlite"),
        vec!["consumer".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    let why = &host
        .failed
        .iter()
        .find(|(name, _)| name == "consumer")
        .expect("consumer failed")
        .1;
    assert!(why.contains("cycle"), "{why}");
}

#[test]
fn a_host_without_a_resources_folder_runs_without_resources() {
    let fixture = Fixture::new();
    let host = Host::with_starts(
        fixture.0.join("nowhere"),
        fixture.0.join("framework.sqlite"),
        vec!["anything".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    assert_eq!(host.failed.len(), 1, "{:?}", host.failed);
}

#[test]
fn only_what_the_start_list_names_starts() {
    let fixture = Fixture::new();
    fixture.resource("base", "script 'server.lua'", "");
    fixture.resource("consumer", "dependency 'base'; script 'server.lua'", "");
    fixture.resource("unused", "script 'server.lua'", "error('never started')");
    let mut host = fixture.host(&["consumer"]);
    assert_eq!(host.running_names(), ["base", "consumer"]);
    host.console("refresh").unwrap();
    assert_eq!(host.bundles.len(), 2);
    assert_eq!(host.running_names(), ["base", "consumer"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

#[test]
fn events_are_rate_limited_queued_once_and_frame_bounded() {
    use super::Outgoing;
    use romevi_session::{FRAME_LIMIT, push};
    let fixture = Fixture::new();
    fixture.resource("quiet", "script 'server.lua'", "");
    let mut host = fixture.host(&["quiet"]);
    host.players(vec![player(1)]);
    // Games' events are not the resources': refused, yet counted against the rate.
    let ping = Event::new("ping", vec![serde_json::json!(1)])
        .unwrap()
        .request()
        .unwrap();
    for _ in 0..resource::MAX_EVENTS_PER_SECOND {
        assert!(matches!(host.frame(1, &ping), Err(Error::BadFrame)));
    }
    assert!(matches!(host.frame(1, &ping), Err(Error::Rate)));

    let queue = |host: &mut Host, event: Event| host.queues.get_mut(&1).unwrap().push_back(event);
    for n in 0..20 {
        queue(
            &mut host,
            Event::new("note", vec![serde_json::json!(n)]).unwrap(),
        );
    }
    let (send, stream) = std::sync::mpsc::channel();
    host.listen(1, 7, send);
    let batches = |stream: &std::sync::mpsc::Receiver<Outgoing>| {
        stream
            .try_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Events(tokens) => Some(tokens),
                Outgoing::Packets(_) | Outgoing::World => None,
            })
            .collect::<Vec<_>>()
    };
    let sent: Vec<Event> = batches(&stream)
        .into_iter()
        .flatten()
        .map(|token| Event::parse(&token).unwrap())
        .collect();
    assert_eq!(sent.len(), 20);
    for (n, event) in sent.iter().enumerate() {
        assert_eq!(event.args, [serde_json::json!(n)], "oldest first");
    }
    host.flush();
    assert!(batches(&stream).is_empty(), "each event is sent once");

    let large = "x".repeat(4000);
    for _ in 0..2 {
        queue(
            &mut host,
            Event::new("large", vec![serde_json::json!(large)]).unwrap(),
        );
    }
    host.flush();
    let sent = batches(&stream);
    assert_eq!(sent.len(), 2);
    for batch in &sent {
        assert!(batch.len() <= push::MAX_EVENTS);
        assert!(format!("EVENTS {}", batch.join(" ")).len() <= FRAME_LIMIT);
    }

    // The stream is gone: the next flush drops it.
    drop(stream);
    queue(
        &mut host,
        Event::new("note", vec![serde_json::json!(0)]).unwrap(),
    );
    host.flush();
    assert!(host.listeners.is_empty());
}

#[test]
fn sqlite_parameters_kvp_isolation_and_sandbox_restrictions() {
    let fixture = Fixture::new();
    let database = fixture.0.join("framework.sqlite");
    {
        let db = storage::open(&database).unwrap();
        let db = db.lock().unwrap();
        assert!(
            db.execute("ATTACH DATABASE 'other.sqlite' AS other", [])
                .is_err()
        );
        assert!(
            db.execute("ATTACH DATABASE ?1 AS other", ["other.sqlite"])
                .is_err()
        );
    }
    fixture.resource(
        "a",
        "script 'server.lua'",
        r#"
        assert(Database.Scalar("SELECT value FROM resource_kvp WHERE resource = 'a' AND key = 'missing'") == nil)
        Storage.Set('greeting', 'hello')
        assert(Storage.Get('greeting') == 'hello')
        Database.Execute('CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL)')
        local id = Database.Insert('INSERT INTO notes (text) VALUES (?)', { "it's; DROP TABLE notes; --" })
        assert(Database.Scalar('SELECT text FROM notes WHERE id = ?', { id }) == "it's; DROP TABLE notes; --")
        assert(not pcall(Database.Query, "ATTACH DATABASE 'other.sqlite' AS other"))
        assert(not pcall(Database.Execute, 'PRAGMA journal_mode = DELETE'))
        assert(not pcall(Database.Transaction, {
            { sql = "INSERT INTO notes (text) VALUES ('kept?')" },
            { sql = 'INSERT INTO nowhere VALUES (1)' },
        }))
        assert(Database.Scalar('SELECT count(*) FROM notes') == 1)
        "#,
    );
    fixture.resource(
        "b",
        "script 'server.lua'",
        "assert(Storage.Get('greeting') == nil)",
    );
    let host = fixture.host(&["a", "b"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    drop(host);

    // Only the storage primitives, no server: what `a` saved is still there.
    let mut runtime = Runtime::new();
    storage::install(&mut runtime, storage::open(&database).unwrap(), None);
    fixture.resource(
        "a",
        "script 'server.lua'",
        "assert(Storage.Get('greeting') == 'hello')",
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["a".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// The resource service end to end: a game on loopback is spawned by a resource, confirms it
/// with its token, and is shown; another game cannot answer with that token.
#[test]
fn a_game_confirms_its_spawn_through_the_service_and_only_with_its_own_token() {
    use romevi_session::{Connection, Pushed};
    use std::time::{Duration, Instant};
    let fixture = Fixture::new();
    fixture.resource(
        "spawner",
        "script 'server.lua'",
        "
        Player.OnJoining(function(player) player:Spawn(Vector3(5.0, 6.0, 7.0), 0.0) end)
        Player.OnSpawned(function(player) print('spawned ' .. player.Name) end)",
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .set_world(&fixture.0.join("world.sqlite"), None)
        .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(
            crate::store::accounts::Store::in_memory(),
            crate::identity::auth::portal::testing::keys(),
        )
        .unwrap(),
    );
    let tickets: Vec<String> = {
        let store = server.shared.accounts.get().unwrap().store();
        ["account-1", "account-2"]
            .iter()
            .map(|account| {
                let profile = store.sign_in(account, "Player", 0).unwrap();
                store.ticket_key().unwrap().issue(profile.id, u64::MAX / 2)
            })
            .collect()
    };
    server
        .set_resource_list(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["spawner".into()],
        )
        .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let heard = |listener: &romevi_session::Listener, name: &str| {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let left = until
                .checked_duration_since(Instant::now())
                .unwrap_or_else(|| panic!("no {name} arrived"));
            match listener.wait(left) {
                Some(Pushed::Events(events)) => {
                    if let Some(event) = events.into_iter().find(|event| event.name == name) {
                        return event;
                    }
                }
                Some(Pushed::Packets(_)) => {}
                Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
                None => panic!("no {name} arrived"),
            }
        }
    };
    let mut game = Connection::join_as(address, "first", "", Some(&tickets[0])).unwrap();
    let listener = game.listen().unwrap();
    game.report_loaded(0).unwrap();
    let spawn = heard(&listener, "romevi:spawn");
    let answer = Event::new("romevi:spawned", vec![spawn.args[1].clone()]).unwrap();
    game.send_event(&answer).unwrap();
    heard(&listener, "romevi:playerSpawned");
    assert!(server.shared.lobby.lock().unwrap().seats[&game.player_id].spawned);

    let mut other = Connection::join_as(address, "second", "", Some(&tickets[1])).unwrap();
    other.report_loaded(0).unwrap();
    assert!(other.send_event(&answer).is_err());
}

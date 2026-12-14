use super::{host::Host, storage};
use romevi_script::{Runtime, ScriptPlayer, Side};
use romevi_session::{
    Error,
    resource::{self, Event},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);
pub(super) struct Fixture(pub(super) PathBuf);
impl Fixture {
    pub(super) fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "romevi-resources-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn resource(&self, name: &str, manifest: &str, server: &str) {
        let root = self.0.join(name);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("manifest.lua"), manifest).unwrap();
        std::fs::write(root.join("server.lua"), server).unwrap();
        std::fs::write(
            root.join("client.lua"),
            b"RegisterNetEvent('pong',function() end)",
        )
        .unwrap();
    }
    fn host(&self, starts: &[&str]) -> Host {
        Host::with_starts(
            self.0.clone(),
            self.0.join("framework.sqlite"),
            starts.iter().map(|s| (*s).into()).collect(),
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("fixture cleanup: {error}");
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
fn resources_obey_dependency_order_cycles_and_server_file_privacy() {
    let fixture = Fixture::new();
    fixture.resource(
        "base",
        "server_script 'server.lua'; client_script 'client.lua'; legacy_client_scripts 'yes'",
        "exports('ready',function() return true end)",
    );
    fixture.resource(
        "consumer",
        "dependency 'base'; server_script 'server.lua'",
        "assert(exports.base:ready())",
    );
    let mut host = fixture.host(&["consumer"]);
    assert_eq!(
        host.bundles
            .iter()
            .map(|b| b.client.info.name.as_str())
            .collect::<Vec<_>>(),
        ["base", "consumer"]
    );
    let files = host.frame(1, "FILES base").unwrap();
    assert!(files.contains("client.lua:"));
    assert!(!files.contains("server.lua:"));
    assert!(matches!(
        host.frame(1, "FETCH base server.lua 0"),
        Err(Error::Resource)
    ));
    assert!(host.console("stop base").is_err());
    host.console("restart consumer").unwrap();
    // A dependency cycle leaves both resources out, flagged, and does not stop the host.
    fixture.resource(
        "base",
        "dependency 'consumer'; server_script 'server.lua'",
        "",
    );
    let host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("other.sqlite"),
        vec!["consumer".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    assert!(
        host.failed
            .iter()
            .any(|(name, reason)| name == "consumer" && reason.contains("cycle")),
        "{:?}",
        host.failed
    );
}

#[test]
fn a_broken_resource_is_flagged_and_left_out_while_the_rest_run() {
    let fixture = Fixture::new();
    fixture.resource(
        "good",
        "server_script 'server.lua'",
        "exports('ready',function() return true end)",
    );
    fixture.resource(
        "bad_manifest",
        "server_script 'server.lua'; this is not lua",
        "",
    );
    fixture.resource(
        "bad_script",
        "server_script 'server.lua'",
        "error('broken on start')",
    );
    fixture.resource(
        "needs_bad",
        "dependency 'bad_script'; server_script 'server.lua'",
        "",
    );
    fixture.resource(
        "needs_good",
        "dependency 'good'; server_script 'server.lua'",
        "assert(exports.good:ready())",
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
            .map(|b| b.client.info.name.as_str())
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
        host.frame(1, "FILES bad_script"),
        Err(Error::Resource)
    ));
    // Refreshing keeps the same outcome rather than failing.
    host.console("refresh").unwrap();
    assert_eq!(host.runtime.names(), ["good", "needs_good"]);
}

#[test]
fn no_resources_folder_still_starts_a_host() {
    let fixture = Fixture::new();
    let host = Host::with_starts(
        fixture.0.join("not-there"),
        fixture.0.join("db.sqlite"),
        vec!["anything".into()],
    )
    .unwrap();
    assert!(host.bundles.is_empty());
    assert_eq!(host.failed.len(), 1);
}

#[test]
fn cfg_start_list_controls_loaded_resources_and_refresh_preserves_it() {
    let fixture = Fixture::new();
    fixture.resource(
        "base",
        "server_script 'server.lua'",
        "exports('ready',function() return true end)",
    );
    fixture.resource(
        "consumer",
        "dependency 'base'; server_script 'server.lua'",
        "assert(exports.base:ready())",
    );
    fixture.resource(
        "unused",
        "server_script 'server.lua'",
        "error('must not start')",
    );
    // The config's start list is authoritative: unlisted resources never start.
    let mut host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["consumer".into()],
    )
    .unwrap();
    assert_eq!(host.runtime.names(), ["base", "consumer"]);
    host.console("refresh").unwrap();
    assert_eq!(host.bundles.len(), 2);
    assert!(host.runtime.errors.is_empty());
}

#[test]
fn events_are_rate_limited_queued_once_and_frame_bounded() {
    let fixture = Fixture::new();
    fixture.resource(
        "chat",
        "server_script 'server.lua'",
        "RegisterNetEvent('ping', function(value) TriggerClientEvent('pong',source,value) end)",
    );
    let mut host = fixture.host(&["chat"]);
    host.players(vec![player(1)]);
    let request = Event::new("ping", vec![serde_json::json!(42)])
        .unwrap()
        .request()
        .unwrap();
    for _ in 0..resource::MAX_EVENTS_PER_SECOND {
        assert_eq!(host.frame(1, &request).unwrap(), "OK");
    }
    assert!(matches!(host.frame(1, &request), Err(Error::Rate)));
    host.outgoing();
    // The push stream takes every event that waits, once, in frames that fit.
    let (send, pushed) = std::sync::mpsc::channel();
    host.listen(1, 0, send);
    let frames = |pushed: &std::sync::mpsc::Receiver<super::Outgoing>| {
        pushed
            .try_iter()
            .map(|outgoing| match outgoing {
                super::Outgoing::Events(tokens) => tokens,
                super::Outgoing::Packets(_) | super::Outgoing::World => {
                    panic!("only events were sent")
                }
            })
            .collect::<Vec<_>>()
    };
    let sent = frames(&pushed);
    assert_eq!(
        sent.iter().map(Vec::len).sum::<usize>(),
        resource::MAX_EVENTS_PER_SECOND
    );
    host.flush();
    assert!(frames(&pushed).is_empty());
    let large = Event::new("large", vec![serde_json::json!("x".repeat(4000))]).unwrap();
    host.queues
        .get_mut(&1)
        .unwrap()
        .extend([large.clone(), large]);
    host.flush();
    let sent = frames(&pushed);
    assert_eq!(sent.len(), 2);
    for tokens in sent {
        let frame = format!("EVENTS {}", tokens.join(" "));
        assert!(frame.len() <= romevi_session::FRAME_LIMIT);
        assert!(tokens.len() <= romevi_session::push::MAX_EVENTS);
    }
    // A stream whose receiver is gone is dropped.
    drop(pushed);
    host.reply(1, "after");
    host.flush();
    assert!(host.listeners.is_empty());
}

#[test]
fn sqlite_parameters_kvp_isolation_and_sandbox_restrictions() {
    let fixture = Fixture::new();
    let direct = storage::open(&fixture.0.join("direct.sqlite")).unwrap();
    assert!(
        direct
            .lock()
            .unwrap()
            .execute("ATTACH DATABASE ':memory:' AS other", [])
            .is_err(),
        "direct connection authorizer must deny ATTACH"
    );
    assert!(
        direct
            .lock()
            .unwrap()
            .execute("ATTACH DATABASE ? AS other", [":memory:"])
            .is_err(),
        "parameterized ATTACH must also be denied"
    );
    fixture.resource("a", "server_script 'server.lua'", r#"
        assert(MySQL.scalar('SELECT value FROM resource_kvp WHERE key=?',{'missing'}) == nil)
        SetResourceKvp('state','saved')
        assert(GetResourceKvp('state')=='saved')
        MySQL.query('CREATE TABLE sample(id INTEGER PRIMARY KEY, label TEXT)',{})
        local id = MySQL.insert.await('INSERT INTO sample(label) VALUES (?)',{"quoted' value"})
        MySQL.query('SELECT label FROM sample WHERE id=?',{id},function(rows) assert(rows[1].label=="quoted' value") end)
        assert(not pcall(MySQL.query,'ATTACH DATABASE ? AS other',{':memory:'}))
        assert(not pcall(MySQL.query,'PRAGMA writable_schema=ON',{}))
        assert(not pcall(MySQL.transaction,{
            {query='INSERT INTO sample(label) VALUES (?)',values={'rolled back'}},
            {query='INSERT INTO missing_table VALUES (?)',values={1}}
        }))
        assert(MySQL.scalar('SELECT COUNT(*) FROM sample',{})==1)
    "#);
    fixture.resource(
        "b",
        "server_script 'server.lua'",
        "assert(GetResourceKvp('state')==nil)",
    );
    let host = fixture.host(&["a", "b"]);
    assert!(host.runtime.errors.is_empty());
    drop(host);
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new(Side::Server);
    storage::install(&mut runtime, db, None);
    let mut bundles = super::catalog::load_selected(&fixture.0, &["a".into(), "b".into()]).bundles;
    let a = bundles.remove(0);
    let mut scripts = a.scripts;
    scripts.files.insert(
        "server.lua".into(),
        b"assert(GetResourceKvp('state')=='saved')".to_vec(),
    );
    runtime.start(&scripts, None).unwrap();
}

#[test]
fn a_resource_spawns_players_and_the_server_shows_them_once_their_game_confirms() {
    let fixture = Fixture::new();
    fixture.resource("spawner", "server_script 'server.lua'", "
        AddEventHandler('playerJoining', function() SpawnPlayer(source, 1.0, 2.0, 10.0, 0.5) end)
        AddEventHandler('romevi:playerSpawned', function() TriggerClientEvent('welcome', source) end)
        RegisterNetEvent('later', function() DespawnPlayer(source) end)");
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
    assert_eq!(
        (
            spawn.args[0]["x"].as_f64(),
            spawn.args[0]["heading"].as_f64()
        ),
        (Some(1.0), Some(0.5))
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
        names(&host).ends_with(&["romevi:playerSpawned".to_owned(), "welcome".to_owned()]),
        "{:?}",
        names(&host)
    );
    // A resource can take the player out again.
    host.frame(1, &Event::new("later", vec![]).unwrap().request().unwrap())
        .unwrap();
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
    fixture.resource("tools", "server_script 'server.lua'", "
        RegisterCommand('heal', function(player) TriggerClientEvent('healed', player) end, true)
        RegisterCommand('wave', function(player) TriggerClientEvent('waved', player) end, false)
        RegisterNetEvent('whoami', function() TriggerClientEvent('admin', source, IsPlayerAdmin(source)) end)");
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
        host.frame(
            id,
            &Event::new(romevi_script::COMMAND_EVENT, vec![serde_json::json!(frame)])
                .unwrap()
                .request()
                .unwrap(),
        )
        .unwrap();
        host.frame(
            id,
            &Event::new("whoami", vec![]).unwrap().request().unwrap(),
        )
        .unwrap();
        host.outgoing();
        host.queues[&id]
            .iter()
            .map(|event| (event.name.clone(), event.args.first().cloned()))
            .collect::<Vec<_>>()
    };
    let player_one = run(&mut host, 1, "/heal");
    assert_eq!(player_one[0].0, "romevi:commandReply");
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
    assert_eq!(run(&mut host, 1, "/kick 2 no")[0].0, "romevi:commandReply");
}

#[test]
fn the_presence_resources_set_is_handed_to_the_leases_per_player() {
    let fixture = Fixture::new();
    fixture.resource(
        "presence",
        "server_script 'server.lua'",
        r#"
        SetRichPresence(-1, "In the city")
        AddEventHandler("playerJoining", function()
            SetDiscordRichPresenceDetails(source, "Just arrived")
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
        "server_script 'server.lua'",
        "\nlocal x = nil\nx.y = 1",
    );
    fixture.resource("bad_syntax", "server_script 'server.lua'", "function(");
    fixture.resource("missing_file", "server_script 'nope.lua'", "");
    fixture.resource(
        "web_page",
        "fx_version 'cerulean'\nfiles {\n  'html/index.html'\n}",
        "",
    );
    fixture.resource("needs_web", "dependency 'web_page'", "");
    fixture.resource("loop_a", "dependency 'loop_b'", "");
    fixture.resource("loop_b", "dependency 'loop_a'", "");
    std::fs::create_dir_all(fixture.0.join("fivem")).unwrap();
    std::fs::write(
        fixture.0.join("fivem/fxmanifest.lua"),
        "fx_version 'cerulean'",
    )
    .unwrap();
    let host = fixture.host(&[
        "bad_script",
        "bad_syntax",
        "missing_file",
        "web_page",
        "needs_web",
        "loop_a",
        "fivem",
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
            "`server_scripts` names nope.lua, which does not exist in {}",
            fixture.0.join("missing_file").display()
        )
    );
    assert!(
        why("web_page").starts_with(
            "manifest.lua line 2: in `files`, `html/index.html` is not a .lua, .json or .txt file"
        ),
        "{}",
        why("web_page")
    );
    assert!(
        why("needs_web")
            .starts_with("it depends on `web_page`, which did not load: manifest.lua line 2"),
        "{}",
        why("needs_web")
    );
    assert!(
        why("loop_a").contains("cycle (loop_a → loop_b → loop_a)"),
        "{}",
        why("loop_a")
    );
    assert!(
        why("fivem").contains("has no manifest.lua; it has FiveM's fxmanifest.lua instead"),
        "{}",
        why("fivem")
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
    fixture.resource("[core]/alpha", "server_script 'server.lua'", "");
    fixture.resource(
        "[core]/beta",
        "dependency 'gamma'; server_script 'server.lua'",
        "",
    );
    fixture.resource("[core]/[deep]/gamma", "server_script 'server.lua'", "");
    fixture.resource("[gameplay]/delta", "server_script 'server.lua'", "");
    fixture.resource("top", "dependency 'delta'; server_script 'server.lua'", "");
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
    fixture.resource("[a]/twin", "server_script 'server.lua'", "");
    fixture.resource("[b]/[c]/twin", "server_script 'server.lua'", "");
    fixture.resource("[b]/single", "server_script 'server.lua'", "");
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
        "server_script 'server.lua'",
        "
        RegisterCommand('run', function(_, args, raw) ExecuteCommand(raw:sub(5)) end, false)
        RegisterNetEvent('check', function()
          TriggerClientEvent('result', source, IsPlayerAceAllowed(source, 'vehicle.spawn'),
            IsAceAllowed('command.add_ace'), IsPrincipalAceAllowed('group.admin', 'command.kick'),
            IsPrincipalAceAllowed('builtin.everyone', 'command.kick'))
        end)",
    );
    fixture.resource(
        "tools",
        "server_script 'server.lua'",
        "RegisterCommand('secret', function() TriggerClientEvent('secret', -1) end, true)
         RegisterCommand('wave', function() TriggerClientEvent('waved', -1) end, false)",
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
        let names: Vec<_> = host.queues[&1].iter().map(|e| e.name.clone()).collect();
        host.queues.get_mut(&1).unwrap().clear();
        names
    };
    let check = |host: &mut Host| {
        host.frame(1, &Event::new("check", vec![]).unwrap().request().unwrap())
            .unwrap();
        host.outgoing();
        let result = host.queues[&1]
            .iter()
            .find(|e| e.name == "result")
            .unwrap()
            .args
            .clone();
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
        host.frame(
            1,
            &Event::new(romevi_script::COMMAND_EVENT, vec![serde_json::json!(line)])
                .unwrap()
                .request()
                .unwrap(),
        )
        .unwrap();
        events(host)
    };
    host.console("start tools").unwrap();
    events(&mut host);
    assert!(!command(&mut host, "/secret").contains(&"secret".to_owned()));
    grant(&host, "add_ace player.1 command.secret allow");
    assert!(command(&mut host, "/secret").contains(&"secret".to_owned()));
    grant(&host, "add_ace builtin.everyone command.secret deny");
    assert_eq!(command(&mut host, "/secret"), ["romevi:commandReply"]);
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

/// ROME VI resources run on the server. A FiveM resource's client scripts are refused with the
/// reason and the way out; with `legacy_client_scripts 'yes'` they are sent to players.
#[test]
fn client_scripts_are_refused_unless_the_resource_asks_for_legacy_mode() {
    let fixture = Fixture::new();
    // As it comes from FiveM.
    fixture.resource(
        "fivem",
        "fx_version 'cerulean'\nserver_script 'server.lua'\nclient_script 'client.lua'",
        "",
    );
    // Marked as legacy.
    fixture.resource(
        "legacy",
        "server_script 'server.lua'\nclient_script 'client.lua'\nshared_script 'shared.lua'\nlegacy_client_scripts 'yes'",
        "assert(Shared == 1)",
    );
    // The ROME VI way: the shared script and the data are the server's own.
    fixture.resource(
        "native",
        "server_script 'server.lua'\nshared_script 'shared.lua'\nfile 'data.json'",
        "assert(Shared == 1 and LoadResourceFile('native', 'data.json') == '{}')",
    );
    for name in ["legacy", "native"] {
        std::fs::write(fixture.0.join(name).join("shared.lua"), "Shared = 1").unwrap();
    }
    std::fs::write(fixture.0.join("native/data.json"), "{}").unwrap();
    let mut host = fixture.host(&["fivem", "legacy", "native"]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(host.running_names(), ["legacy", "native"]);
    let (_, why) = host
        .failed
        .iter()
        .find(|(name, _)| name == "fivem")
        .expect("the FiveM resource is refused");
    assert!(
        why.contains("manifest.lua line 3")
            && why.contains("`client.lua`")
            && why.contains("runs on the server")
            && why.contains("legacy_client_scripts 'yes'"),
        "{why}"
    );
    // Players get the legacy resource's scripts, and nothing of the other.
    let files = host.frame(1, "FILES legacy").unwrap();
    assert!(
        files.contains("client.lua:") && files.contains("shared.lua:"),
        "{files}"
    );
    let files = host.frame(1, "FILES native").unwrap();
    assert!(
        files.contains("manifest.lua:")
            && !files.contains("shared.lua")
            && !files.contains("data.json"),
        "{files}"
    );
    assert!(matches!(
        host.frame(1, "FETCH native shared.lua 0"),
        Err(Error::Resource)
    ));
}

/// A chat resource's server script runs what a player typed as that player, and hears the
/// answer to show it in its page: no script in the player's game is involved.
#[test]
fn a_server_script_runs_a_command_as_the_player_who_typed_it() {
    let fixture = Fixture::new();
    fixture.resource(
        "chat",
        "server_script 'server.lua'",
        "
        RegisterNetEvent('typed', function(line) ExecuteCommand(line, source) end)
        AddEventHandler('romevi:commandReply', function(player, text)
          TriggerClientEvent('shown', player, text)
        end)",
    );
    fixture.resource(
        "tools",
        "server_script 'server.lua'",
        "RegisterCommand('secret', function(player) TriggerClientEvent('secret', player) end, true)
         RegisterCommand('wave', function(player) TriggerClientEvent('waved', player) end, false)",
    );
    let mut host = fixture.host(&["chat", "tools"]);
    host.players(vec![player(1)]);
    let typed = |host: &mut Host, line: &str| {
        host.frame(
            1,
            &Event::new("typed", vec![serde_json::json!(line)])
                .unwrap()
                .request()
                .unwrap(),
        )
        .unwrap();
        // The command leaves the script on one pass and its effects on the next.
        host.outgoing();
        host.outgoing();
        let names: Vec<_> = host.queues[&1].iter().map(|e| e.name.clone()).collect();
        host.queues.get_mut(&1).unwrap().clear();
        names
    };
    // Unrestricted: the player's to run, and it runs with them as its source.
    assert_eq!(typed(&mut host, "/wave"), ["waved"]);
    // Restricted: the player's permissions decide, not the chat resource's.
    grant(&host, "add_ace resource.chat command allow");
    let refused = typed(&mut host, "secret");
    assert!(!refused.contains(&"secret".to_owned()), "{refused:?}");
    assert!(refused.contains(&"shown".to_owned()), "{refused:?}");
    grant(&host, "add_ace player.1 command.secret allow");
    assert!(typed(&mut host, "/secret").contains(&"secret".to_owned()));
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
        "server_script 'server.lua'",
        "
        AddSafeZone('spawn', 1.0, 2.0, 3.0, 25.0)
        SetFireAllowed(false)
        AddEventHandler('onResourceStop', function(name)
            if name == GetCurrentResourceName() then
                AddSafeZone('late', 1.0, 2.0, 3.0, 25.0)
                SetFireAllowed(false)
                AddExplosion(1.0, 2.0, 3.0, 2, 1.0)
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
    // Its rules went with it (`Shared::resource_stopped`); what its stop handler set is not
    // taken, but an order is.
    assert_eq!(owners(host.outgoing()), [("arena".to_owned(), "explode")]);
}

#[test]
fn resources_set_fight_rules_and_hear_of_damage_and_deaths() {
    let fixture = Fixture::new();
    fixture.resource(
        "arena",
        "server_script 'server.lua'",
        "
        SetWeaponDamage('WEAPONSPEC_TEST', 40)
        SetWeaponDamage(0x63701876, nil)
        SetFriendlyFire(false)
        SetPlayerTeam(1, 'blue')
        AddSafeZone('spawn', 1.0, 2.0, 3.0, 25.0)
        RemoveSafeZone('old')
        assert(not pcall(AddSafeZone, 'bad', 0, 0, 0, -1))
        assert(not pcall(SetWeaponDamage, 1, 5000))
        AddEventHandler('romevi:playerDamaged', function(hit)
            TriggerClientEvent('hurt', source, hit.attacker, hit.damage, GetPlayerHealth(source))
        end)
        AddEventHandler('romevi:playerDied', function(death)
            TriggerClientEvent('died', source, death.killer)
        end)",
    );
    let mut host = fixture.host(&["arena"]);
    host.players(vec![player(1), player(2)]);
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
    host.runtime.lifecycle(
        &Event::new(
            "romevi:playerDamaged",
            vec![serde_json::json!({"attacker": 2, "weapon": 1, "damage": 50.0, "health": 150.0, "bone": 0})],
        )
        .unwrap(),
        1,
    );
    host.runtime.lifecycle(
        &Event::new(
            "romevi:playerDied",
            vec![serde_json::json!({"killer": 2, "weapon": 1})],
        )
        .unwrap(),
        1,
    );
    host.outgoing();
    let sent: Vec<_> = host.queues[&1]
        .iter()
        .filter(|event| event.name == "hurt" || event.name == "died")
        .map(|event| (event.name.clone(), event.args.clone()))
        .collect();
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
        "server_script 'server.lua'",
        "
        SetExplosionAllowed(21, false)
        SetExplosionAllowed('all', true)
        SetExplosionDamage(0, 80, 6)
        SetExplosionDamage(0, nil)
        SetProjectileAllowed('WEAPONSPEC_TEST', false)
        SetProjectileAllowed(0x9C7767FE, true)
        SetFireAllowed(false)
        AddNoBlastZone('spawn', 1.0, 2.0, 3.0, 25.0)
        RemoveNoBlastZone('old')
        AddExplosion(10.0, 20.0, 30.0, 4)
        AddExplosion(10.0, 20.0, 30.0, 7, 0.5, 2)
        StartFire(5.0, 6.0, 7.0, 1)
        SetPlayerOnFire(2)
        assert(not pcall(SetExplosionAllowed, -1, true))
        assert(not pcall(SetExplosionDamage, 'all', 10))
        assert(not pcall(SetExplosionDamage, 0, 5000))
        assert(not pcall(AddNoBlastZone, 'bad', 0, 0, 0, -1))
        assert(not pcall(AddExplosion, 0/0, 0, 0, 4))
        assert(not pcall(AddExplosion, 0, 0, 0, 4, 10))
        assert(not pcall(StartFire, 1e9, 0, 0))
        assert(not pcall(SetPlayerOnFire, 0))
        AddEventHandler('romevi:explosion', function(e)
            TriggerClientEvent('boom', source, e.type, e.x, e.owner, e.projectile)
        end)
        AddEventHandler('romevi:projectile', function(p)
            TriggerClientEvent('launched', source, p.weapon, p.vx)
        end)
        AddEventHandler('romevi:fire', function(f)
            TriggerClientEvent('burning', source, f.player)
        end)
        AddEventHandler('romevi:playerDamaged', function(hit)
            TriggerClientEvent('hurt', source, hit.cause, hit.attacker)
        end)",
    );
    let mut host = fixture.host(&["range"]);
    host.players(vec![player(1), player(2)]);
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
        host.runtime
            .lifecycle(&Event::new(name, vec![body]).unwrap(), 1);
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
    let sent: Vec<_> = host.queues[&1]
        .iter()
        .filter(|event| ["boom", "launched", "burning", "hurt"].contains(&event.name.as_str()))
        .map(|event| (event.name.clone(), event.args.clone()))
        .collect();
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
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new(Side::Server);
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "garage",
        "server_script 'server.lua'",
        r#"
        local car = CreateVehicle(0x1234, 10.0, 20.0, 1.0, 90.0)
        assert(car >= 1048576)
        assert(DoesEntityExist(car) and not DoesEntityExist(car + 1))
        assert(GetEntityType(car) == 2 and GetEntityModel(car) == 0x1234)
        local at = GetEntityCoords(car)
        assert(at.x == 10.0 and at.y == 20.0 and at.z == 1.0)
        assert(math.abs(GetEntityHeading(car) - 90.0) < 0.01)
        assert(NetworkGetEntityOwner(car) == -1)
        assert(GetEntityCreator(car) == 'garage')
        assert(GetEntityPopulationType(car) == 7 and GetEntityPopulationType(1) == 0)
        assert(GetVehicleDoorLockStatus(car) == 1)
        SetVehicleDoorsLocked(car, 2)
        assert(GetVehicleDoorLockStatus(car) == 2)
        SetEntityCoords(car, 1.0, 2.0, 3.0)
        assert(GetEntityCoords(car).x == 1.0)
        SetVehicleEngineHealth(car, 250.0)
        assert(GetVehicleEngineHealth(car) == 250.0)
        SetEntityOrphanMode(car, 2)
        assert(not pcall(SetEntityOrphanMode, car, 7))
        assert(GetPedInVehicleSeat(car, -1) == 0)
        -- Nobody is in the world to seat.
        assert(not pcall(SetPedIntoVehicle, 1, car, -1))
        -- A model by its name is its 64-bit key; a 32-bit name hash is no model key.
        local airbus = CreateVehicle('airbus', 30.0, 20.0, 1.0)
        assert(GetEntityModel(airbus) == GetModelKey('airbus'))
        assert(GetEntityModel(airbus) == 0xEEBAE6AD3830E800)
        assert(GetEntityModel(CreateVehicle(GetModelKey('airbus'), 40.0, 20.0, 1.0)) == GetModelKey('airbus'))
        assert(GetEntityModel(CreateVehicle(GetHashKey('airbus'), 50.0, 20.0, 1.0)) ~= GetModelKey('airbus'))
        assert(not pcall(CreateVehicle, '', 0.0, 0.0, 0.0))
        assert(not pcall(CreateVehicle, {}, 0.0, 0.0, 0.0))
        for _, other in ipairs(GetAllVehicles()) do
            if other ~= car then DeleteEntity(other) end
        end
        local all = GetAllVehicles()
        assert(#all == 1 and all[1] == car)
        WreckVehicle(car)
        assert(IsVehicleDestroyed(car) and GetVehicleEngineHealth(car) == -4000.0)
        assert(not pcall(CreateVehicle, 0, 0.0, 0.0, 0.0))
        AddEventHandler('romevi:enteringVehicle', function(entering)
            if entering.seat == -1 then CancelEvent() end
        end)
        garage = car
        "#,
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["garage".into()]).bundles;
    runtime.start(&bundles[0].scripts, None).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let car = server.shared.vehicles()[0];
    let pending = |seat| super::super::driving::Pending::Seat {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        entity: car,
        seat,
    };
    for (seat, refused) in [(-1, true), (0, false)] {
        let pending = pending(seat);
        assert_eq!(runtime.lifecycle_cancellable(&pending.event(), 1), refused);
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
    let mut runtime = Runtime::new(Side::Server);
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "instances",
        "server_script 'server.lua'",
        r#"
        -- Nobody is here: no player to move, and every bucket is 0's.
        assert(GetPlayerRoutingBucket(1) == 0)
        SetPlayerRoutingBucket(1, 3)
        assert(not pcall(SetPlayerRoutingBucket, 1, -1))
        assert(not pcall(SetEntityRoutingBucket, 1, 3))
        local car = CreateVehicle(0x1234, 10.0, 20.0, 1.0)
        assert(GetEntityRoutingBucket(car) == 0)
        SetEntityRoutingBucket(car, 7)
        assert(GetEntityRoutingBucket(car) == 7)
        local open = GetRoutingBuckets()
        assert(#open == 2 and open[1] == 0 and open[2] == 7)
        assert(#GetPlayersInRoutingBucket(7) == 0)
        SetRoutingBucketPopulationEnabled(7, false)
        SetRoutingBucketEntityLockdownMode(7, 'strict')
        SetRoutingBucketEntityLockdownMode(7, 'relaxed')
        assert(not pcall(SetRoutingBucketEntityLockdownMode, 7, 'locked'))
        -- Its own time and weather; bucket 0 follows the server's.
        SetRoutingBucketTime(7, 6, 30)
        FreezeRoutingBucketTime(7, true)
        local hour, minute = GetRoutingBucketTime(7)
        assert(hour == 6 and minute == 30)
        assert(not pcall(SetRoutingBucketTime, 7, 24, 0))
        SetRoutingBucketWeather(7, GetHashKey('CLEAR'))
        assert(GetRoutingBucketWeather(7) == GetHashKey('CLEAR'))
        assert(GetRoutingBucketWeather(0) == 0)
        assert(not pcall(SetRoutingBucketTime, 0, 6, 0))
        assert(not pcall(SetRoutingBucketWeather, 0, 1))
        assert(not pcall(FreezeRoutingBucketTime, 0, true))
        -- Deleted: its entities leave the world; bucket 0 is never deleted.
        assert(DeleteRoutingBucket(7) == true)
        assert(not DoesEntityExist(car))
        assert(DeleteRoutingBucket(7) == false)
        assert(not pcall(DeleteRoutingBucket, 0))
        assert(#GetRoutingBuckets() == 1)
        "#,
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["instances".into()]).bundles;
    runtime.start(&bundles[0].scripts, None).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    assert!(server.shared.vehicles().is_empty());
}

/// Resources keep models out of the shared streets: by model (`SetStreetModelAllowed`), and by
/// cancelling `romevi:streetEntity`, which names the model, the kind and the place. A model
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
        "server_script 'server.lua'",
        r#"
        SetStreetModelAllowed(0x1111, false)
        SetStreetModelAllowed(0x2222, false)
        SetStreetModelAllowed(0x2222, true)
        assert(not pcall(SetStreetModelAllowed, 0, false))
        -- By name or by key, the same model.
        SetStreetModelAllowed('airbus', false)
        SetStreetModelAllowed('bogan', false)
        SetStreetModelAllowed(GetModelKey('bogan'), true)
        AddEventHandler('romevi:streetEntity', function(entity)
            assert(entity.kind == 'ped' or entity.kind == 'vehicle')
            assert(#entity.position == 3)
            if entity.model == 0x3333 and entity.position[1] > 100.0 then CancelEvent() end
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
    assert!(host.runtime.listens(crate::streets::STREET_ENTITY));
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
    };
    let asked = crate::streets::Asked {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        proposals: vec![
            ambient(1, 0x1111, 0.0),
            ambient(2, 0x2222, 0.0),
            ambient(3, 0x3333, 50.0),
            ambient(4, 0x3333, 150.0),
        ],
    };
    let events = server.shared.street_events(&asked);
    assert_eq!(
        events.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        [2, 3, 4],
        "a model refused already is not asked about"
    );
    let cancelled: Vec<u32> = events
        .iter()
        .filter(|(_, event)| host.runtime.lifecycle_cancellable(event, 1))
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(cancelled, [4]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
    assert!(!server.shared.street_model_refused(0x1111));
    assert!(!host.runtime.listens(crate::streets::STREET_ENTITY));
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
            crate::entities::Orphan::Keep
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
    let mut runtime = Runtime::new(Side::Server);
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "guards",
        "server_script 'server.lua'",
        r#"
        local guard = CreatePed(4, 0x1234, 10.0, 20.0, 1.0, 45.0)
        assert(guard >= 1048576 and GetEntityType(guard) == 1)
        assert(GetEntityModel(guard) == 0x1234 and GetEntityCoords(guard).x == 10.0)
        assert(GetEntityHealth(guard) == 200 and GetEntityMaxHealth(guard) == 200)
        SetPedMaxHealth(guard, 300)
        SetEntityHealth(guard, 250)
        assert(GetEntityHealth(guard) == 250 and GetEntityMaxHealth(guard) == 300)
        SetPedArmour(guard, 40)
        assert(GetPedArmour(guard) == 40)
        GiveWeaponToPed(guard, -1716589765, 100, false, true)
        assert(GetSelectedPedWeapon(guard) == 2578377531)
        SetEntityInvincible(guard, true)
        assert(GetEntityInvincible(guard))
        local ok, group = AddRelationshipGroup('GUARDS')
        assert(ok and group == GetHashKey('GUARDS'))
        SetPedRelationshipGroupHash(guard, group)
        assert(GetPedRelationshipGroupHash(guard) == group)
        SetRelationshipBetweenGroups(5, group, GetHashKey('PLAYER'))
        assert(GetRelationshipBetweenGroups(group, GetHashKey('PLAYER')) == 5)
        assert(not pcall(SetRelationshipBetweenGroups, 9, group, group))
        ClearRelationshipBetweenGroups(5, group, GetHashKey('PLAYER'))
        assert(GetRelationshipBetweenGroups(group, GetHashKey('PLAYER')) == 255)
        TaskGoToCoordAnyMeans(guard, 15.0, 20.0, 1.0, 2.0)
        local task, number, ended = GetPedTask(guard)
        assert(task == 'goTo' and number == 1 and not ended)
        TaskWanderStandard(guard)
        TaskCombatPed(guard, 3)
        TaskPlayAnim(guard, 'amb@world', 'idle', 8.0, 8.0, -1, 1)
        assert(select(2, GetPedTask(guard)) == 4)
        assert(not pcall(TaskCombatPed, guard, guard), 'not itself')
        assert(not pcall(TaskGoToCoordAnyMeans, 1, 0.0, 0.0, 0.0), 'a player is not a ped')
        local car = CreateVehicle(0x99, 10.0, 25.0, 1.0)
        TaskEnterVehicle(guard, car, 10000, -1)
        assert(GetPedInVehicleSeat(car, -1) == guard)
        local driver = CreatePedInsideVehicle(car, 4, 's_m_x_aa_airlineattendant_00', 0)
        assert(GetPedInVehicleSeat(car, 0) == driver)
        assert(GetEntityModel(driver) == GetModelKey('s_m_x_aa_airlineattendant_00'))
        -- Two peds is this resource's limit.
        assert(not pcall(CreatePed, 4, 0x1234, 0.0, 0.0, 0.0, 0.0))
        TaskLeaveVehicle(guard, car, 0)
        assert(GetPedInVehicleSeat(car, -1) == 0)
        local peds = GetAllPeds()
        assert(#peds == 2)
        -- The game's second flag set (its animation task's AI flags), after the first.
        TaskPlayAnim(driver, 'amb@world', 'idle', 8.0, 8.0, 2000, 1, 1)
        SetEntityHealth(driver, 0)
        assert(IsPedDeadOrDying(driver) and IsEntityDead(driver))

        local crate = CreateObject('prop_am_barrier_rope_01c', 1.0, 2.0, 3.0, true, true, false)
        assert(GetEntityType(crate) == 3 and not IsEntityPositionFrozen(crate))
        assert(GetEntityModel(crate) == 0x0CEE2D4BBA4C2556)
        FreezeEntityPosition(crate, true)
        assert(IsEntityPositionFrozen(crate))
        local door = GetHashKey('compound_gate')
        assert(not IsDoorRegisteredWithSystem(door))
        AddDoorToSystem(door, 0x66, 4.0, 5.0, 6.0, false, false, false)
        assert(IsDoorRegisteredWithSystem(door) and DoorSystemGetDoorState(door) == 0)
        DoorSystemSetDoorState(door, 1, false, false)
        assert(DoorSystemGetDoorState(door) == 1)
        assert(not pcall(DoorSystemSetDoorState, door, 7), 'states are 0 and 1')
        assert(not pcall(DoorSystemSetDoorState, crate, 1), 'a crate is not a door')
        assert(DoorSystemGetDoorState(crate) == nil)
        -- Added again, it is the same door somewhere else, unlocked.
        AddDoorToSystem(door, 0x66, 4.0, 5.0, 7.0)
        assert(DoorSystemGetDoorState(door) == 0)
        assert(not pcall(AddDoorToSystem, 0, 0x66, 4.0, 5.0, 6.0), 'a hash is not 0')
        local pickup = CreatePickup(0x77, 7.0, 8.0, 9.0, 30)
        assert(IsPickupAvailable(pickup) and not IsPickupAvailable(crate))
        assert(not pcall(CreatePickup, 0x77, 0.0, 0.0, 0.0, -1))
        assert(#GetAllObjects() == 3)
        local kept = CreateVehicle(0x99, 30.0, 25.0, 1.0)
        SetEntityOrphanMode(kept, 2)
        made = { guard = guard, crate = crate, car = car }
        "#,
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["guards".into()]).bundles;
    runtime.start(&bundles[0].scripts, None).unwrap();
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
    let relations = shared.relations.lock().unwrap().clone();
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

/// A player's id where a ped's is taken (`GetPlayerPed(player)` is the player's id): health
/// and its maximum, the weapon in hand, and giving a weapon and armour, which are orders to the
/// player's game. The calls the server cannot do for a player say so, naming the id as a
/// player's.
#[test]
fn ped_functions_take_a_player_s_id_where_the_server_can_do_it() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = &server.shared;
    // A player in free roam whose game reported a pose: a weapon in hand, 150 of 200 health.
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
            &crate::Requester {
                id,
                connection: member.connection,
            },
            &sync,
        )
        .unwrap();
    // Its push stream: where the orders to its game go.
    let (stream, orders) = std::sync::mpsc::channel();
    shared
        .streams
        .lock()
        .unwrap()
        .insert(id, (member.connection, stream));
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new(Side::Server);
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "mode",
        "server_script 'server.lua'",
        &format!(
            r#"
        local ped = GetPlayerPed({id})
        assert(ped == {id})
        assert(GetEntityMaxHealth(ped) == 200)
        assert(GetSelectedPedWeapon(ped) == 0x1B06D571)
        GiveWeaponToPed(ped, GetHashKey('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'), 250, false, true)
        SetPedArmour(ped, 100)
        SetEntityHealth(ped, 120)
        -- What the server does not keep or do for a player is named as such.
        for _, call in ipairs({{
            function() return GetPedArmour(ped) end,
            function() SetPedMaxHealth(ped, 300) end,
            function() SetEntityInvincible(ped, true) end,
            function() RemoveAllPedWeapons(ped) end,
            function() TaskPlayAnim(ped, 'amb@world', 'idle', 8.0, 8.0, -1, 1) end,
        }}) do
            local ok, why = pcall(call)
            assert(not ok and tostring(why):find("is a player's id"), tostring(why))
        end
        -- A shared ped's call on nothing says it is not one.
        local ok, why = pcall(SetPedArmour, 1048576 + 77, 10)
        assert(not ok and tostring(why):find('is not a shared ped'), tostring(why))
        -- Nor are orders sent for a player who is not there.
        assert(not pcall(GiveWeaponToPed, 999, 1))
        "#,
            id = id.get()
        ),
    );
    let bundles = super::catalog::load_selected(&fixture.0, &["mode".into()]).bundles;
    runtime.start(&bundles[0].scripts, None).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let ordered: Vec<Event> = orders
        .try_iter()
        .flat_map(|outgoing| match outgoing {
            super::Outgoing::Events(tokens) => tokens,
            super::Outgoing::Packets(_) | super::Outgoing::World => Vec::new(),
        })
        .map(|token| Event::parse(&token).unwrap())
        .collect();
    let named = |name: &str| ordered.iter().find(|event| event.name == name);
    assert_eq!(
        named("romevi:giveWeapon").map(|event| event.args.clone()),
        Some(vec![serde_json::json!(romevi_session::natives::joaat(
            "WEAPONSPEC_PISTOL_SERVICE_DEFAULT"
        ))])
    );
    assert_eq!(
        named("romevi:armour").map(|event| event.args.clone()),
        Some(vec![serde_json::json!(100)])
    );
    // The health is the server's word, ordered as damage is.
    assert_eq!(
        named(crate::referee::DAMAGE).map(|event| event.args[0]["health"].clone()),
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
    let picking = super::super::driving::Pending::Pickup {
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
    let events: Vec<Event> = host
        .queues
        .get_mut(&1)
        .map(|queue| queue.drain(..).collect())
        .unwrap_or_default();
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
        "server_script 'server.lua'",
        "
        Clock = InGameFunction(function(hour) while true do Wait(1000) end end)
        Effects = InGameFunction(function(accuracy) return accuracy * 2 end)
        RegisterKeyMapping('mode:menu', 'Menu', 'keyboard', 'F5')
        AddEventHandler('playerJoining', function()
            Clock:run(source, 12)
            SpawnPlayer(source, 1.0, 2.0, 10.0, 0.0)
        end)
        AddEventHandler('romevi:playerSpawned', function()
            local player = source
            Effects:run(player, 21):onDone(function(ok, doubled)
                TriggerClientEvent('effects', player, ok, doubled)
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
    host.runtime
        .lifecycle(&Event::new("romevi:playerSpawned", vec![]).unwrap(), 1);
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
        "server_script 'server.lua'",
        "
        Effects = InGameFunction(function(accuracy) return accuracy end)
        RegisterNetEvent('go', function()
            local player = source
            Effects:run(player, 1):onDone(function(ok, why) TriggerClientEvent('done', player, ok, why) end)
        end)
        ",
    );
    let mut host = fixture.host(&["mode"]);
    host.players(vec![player(1)]);
    host.outgoing();
    host.pull(1);
    host.frame(1, &Event::new("go", vec![]).unwrap().request().unwrap())
        .unwrap();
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
    assert!(
        host.queues[&1]
            .iter()
            .any(|event| event.name == "done" && event.args[0] == serde_json::json!(false))
    );
}

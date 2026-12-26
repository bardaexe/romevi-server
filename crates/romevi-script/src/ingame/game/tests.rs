// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions end to end: a server resource defines and runs them, a game runs them, and
//! what the game answers reaches the server's script.
use super::*;
use crate::{Outbound, Runtime};
use romevi_session::resource::{ResourceInfo, cache::CachedResource};
use serde_json::json;
use std::time::Duration;

fn bundle(name: &str, script: &str) -> CachedResource {
    CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: String::new(),
        },
        files: BTreeMap::from([
            ("manifest.lua".to_owned(), b"script 'server.lua'".to_vec()),
            ("server.lua".to_owned(), script.as_bytes().to_vec()),
        ]),
    }
}

/// A game whose natives answer from a list (`PLAYER_PED_ID` is entity 7, `GET_ENTITY_HEALTH` 150,
/// every model is valid and loaded) and which notes what was called.
#[derive(Default)]
struct FakeGame {
    calls: Mutex<Vec<(String, Vec<serde_json::Value>)>>,
}

impl Game for FakeGame {
    fn invoke(
        &self,
        _: &str,
        hash: u64,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        let table = romevi_natives::table();
        let name = table.by_hash(hash).map(|n| n.name).unwrap_or_default();
        if let Ok(mut calls) = self.calls.lock() {
            calls.push((name.to_owned(), args));
        }
        Ok(match name {
            "PLAYER_PED_ID" => vec![json!(format!("{:032X}", 7))],
            "GET_ENTITY_HEALTH" => vec![json!(150)],
            "IS_MODEL_VALID" | "HAS_MODEL_LOADED" => vec![json!(true)],
            "_GET_PED_EQUIPPED_WEAPON_GUID" => vec![json!(GUID)],
            "_GET_RANDOM_POINT_NEAR_COORDS" => vec![json!(true), json!({ "struct": POINT })],
            _ => vec![],
        })
    }

    fn map_props(
        &self,
        _: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<Vec<serde_json::Value>, String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(("mapProps".to_owned(), args));
        }
        Ok(vec![
            json!({"model": 7, "position": [1.0, 2.0, 3.0], "rotation": [0.0, 0.0, 90.0], "distance": 1.5}),
            json!({"model": -2, "position": [4.0, 5.0, 6.0], "distance": 2.5}),
        ])
    }
}

/// The weapon GUID `_GET_PED_EQUIPPED_WEAPON_GUID` writes.
const GUID: &str = "000000000000000A000000000000000B";
/// The struct `_GET_RANDOM_POINT_NEAR_COORDS` leaves: the point (4, 5, 6) at offset 8.
const POINT: &str = "0000000000000000000080400000A0400000C0400000000000000000";

/// A server and one player's game, and the turns between them.
/// Player `id` as the server lists them to the resources.
fn listed(id: u64) -> crate::ScriptPlayer {
    crate::ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

struct World {
    server: Runtime,
    game: Runner,
    natives: Arc<FakeGame>,
    now: Duration,
    logs: Vec<String>,
    pages: Vec<Page>,
    /// The game's time for in-game functions each frame.
    budget: Duration,
}

impl World {
    fn new(script: &str) -> Self {
        let mut server = Runtime::new();
        server.player_joined(1);
        server.start(&bundle("hud", script)).unwrap();
        // Player.Get finds only the players the running resources were told of.
        server.set_players(&[listed(1)]);
        let natives = Arc::new(FakeGame::default());
        Self {
            server,
            game: Runner::new(Some(Arc::clone(&natives) as Arc<dyn Game>)),
            natives,
            now: Duration::ZERO,
            logs: Vec::new(),
            pages: Vec::new(),
            budget: Duration::from_millis(50),
        }
    }

    /// One server turn and one game frame; what the server sent to games other than 1's is
    /// returned.
    fn frame(&mut self, keys: Keys) -> Vec<Outbound> {
        self.now += Duration::from_millis(16);
        self.server.tick(self.now, Duration::from_millis(50));
        let mut others = Vec::new();
        for outbound in self.server.drain() {
            match outbound {
                Outbound::Define {
                    target: 1,
                    resource,
                    function,
                    compatible,
                } => self.game.define(&resource, &function, compatible),
                Outbound::Forget { resource } => self.game.forget(&resource),
                Outbound::Run {
                    player: 1,
                    resource,
                    task,
                    function,
                    mut args,
                } => {
                    // As the client does: API objects become this game's handles; player 1's
                    // ped is entity 7, and the game has no shared entity.
                    romevi_session::native_args::resolve_arguments(
                        &mut args,
                        &|_| None,
                        &|player| (player == 1).then_some(7),
                    );
                    self.game.run(&resource, task, &function, args)
                }
                Outbound::Send {
                    player: 1,
                    resource,
                    task,
                    data,
                } => self.game.send(&resource, task, data),
                Outbound::Cancel {
                    player: 1,
                    resource,
                    task,
                } => self.game.cancel(&resource, task),
                Outbound::Log { message, .. } => self.logs.push(message),
                other => others.push(other),
            }
        }
        self.game.frame(self.now, keys, self.budget);
        let turn = self.game.take();
        for (_, message) in turn.logs {
            self.logs.push(format!("game: {message}"));
        }
        for error in turn.errors {
            self.logs.push(format!("game error: {error}"));
        }
        self.pages.extend(turn.pages);
        for packet in turn.packets {
            match packet {
                ToServer::Done { task, results } => self.server.function_done(1, task, &results),
                ToServer::Failed { task, error } => self.server.function_failed(1, task, &error),
                ToServer::Report { task, data } => self.server.function_report(1, task, &data),
                _ => {}
            }
        }
        others
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame(Keys::default());
        }
    }

    fn global<T: mlua::FromLua>(&self, name: &str) -> T {
        self.server.resources["hud"]
            .vm
            .lua
            .globals()
            .get(name)
            .unwrap()
    }

    fn errors(&mut self) -> Vec<String> {
        self.server.errors.drain(..).collect()
    }
}

#[test]
fn a_run_returns_what_the_function_returned_and_errors_name_the_server_script() {
    let mut world = World::new(
        r#"
        Health = InGameFunction(function(extra)
            local ped = Native.Player.PLAYER_PED_ID()
            Thread.Wait(0)
            return Native.Entity.GET_ENTITY_HEALTH(ped) + extra, Vector3(1, 2, 3)
        end)
        local Broken = InGameFunction(function()
            Thread.Wait(0)
            error('broken on purpose')
        end)
        Thread.Create(function()
            Result, Where = Health:Run(Player.Get(1), 50):Await()
            local ok, why = pcall(function() return Broken:Run(1):Await() end)
            Why = why
            Broken:Run(1):Then(nil, function(error) Done = { false, error } end)
        end)
        "#,
    );
    world.frames(12);
    assert_eq!(world.global::<i64>("Result"), 200);
    let lua = &world.server.resources["hud"].vm.lua;
    assert!(
        lua.load("return Where == Vector3(1, 2, 3)")
            .eval::<bool>()
            .unwrap()
    );
    let why: String = world.global("Why");
    assert!(why.contains("hud/server.lua:9: broken on purpose"), "{why}");
    let done: mlua::Table = world.global("Done");
    assert!(!done.get::<bool>(1).unwrap());
    // The console has each failure, with the server script's file and line.
    let errors = world.errors();
    assert_eq!(
        errors
            .iter()
            .filter(|e| e.contains("player 1's game: hud/server.lua:9: broken on purpose"))
            .count(),
        2,
        "{errors:?}"
    );
}

#[test]
fn messages_go_in_reports_come_out_and_a_cancelled_run_stops() {
    let mut world = World::new(
        r#"
        local Counter = InGameFunction(function(step)
            local total = 0
            Server.OnMessage(function(data) total = total + data.add end)
            while true do
                if total >= 3 then
                    Server.Report({ total = total })
                    total = 0
                end
                Thread.Wait(0)
            end
        end)
        Reports = {}
        Thread.Create(function()
            Task = Counter:Run(Player.Get(1), 1)
            Task:OnReport(function(data) Reports[#Reports + 1] = data.total end)
            Task:Send({ add = 2 })
            Thread.Wait(50)
            Task:Send({ add = 1 })
            Thread.Wait(50)
            Task:Cancel()
            Cancelled = select(2, pcall(Task.Await, Task))
        end)
        "#,
    );
    world.frames(20);
    let reports: Vec<i64> = world.global("Reports");
    assert_eq!(reports, [3]);
    let cancelled: String = world.global("Cancelled");
    assert!(cancelled.contains("cancelled"), "{cancelled}");
    assert!(world.game.spaces["hud"].runs.is_empty());
}

#[test]
fn helpers_page_keys_and_a_key_watched_on_the_server() {
    let mut world = World::new(
        r#"
        Double = InGameFunction(function(n) return n * 2 end)
        local Hud = InGameFunction(function()
            Nui.OnCallback('close', function(data) return { closed = data.why } end)
            Nui.Send({ value = Double(21) })
            Nui.SetFocus(true, true)
            while not Key.WasPressed('E') do Thread.Wait(0) end
            return Key.IsDown('e'), Key.IsDown('F5')
        end)
        Opened, Closed = 0, 0
        Key.OnPressed('F5', function(player) Opened = Opened + player.Id end)
        Key.OnReleased('F5', function(player) Closed = Closed + player.Id end)
        Timer.After(0, function() Keys = { Hud:Run(1):Await() } end)
        "#,
    );
    world.frames(3);
    assert!(world.pages.contains(&Page::Message {
        resource: "hud".into(),
        data: json!({"value": 42}),
    }));
    assert!(world.pages.contains(&Page::Callback {
        resource: "hud".into(),
        name: "close".into(),
    }));
    assert!(world.game.takes("hud", "close"));
    world
        .game
        .callback("hud", "close", 9, &json!({"why": "done"}));
    assert!(world.game.take().pages.contains(&Page::Reply {
        id: 9,
        status: 200,
        body: json!({"closed": "done"}),
    }));
    let press = |held: &[u32], pressed: &[u32], released: &[u32]| Keys {
        held: held.to_vec(),
        pressed: pressed.to_vec(),
        released: released.to_vec(),
    };
    world.frame(press(&[0x45, 0x74], &[0x45, 0x74], &[]));
    world.frame(press(&[], &[], &[0x74]));
    world.frames(3);
    let keys: Vec<bool> = world.global("Keys");
    assert_eq!(keys, [true, true]);
    assert_eq!(world.global::<i64>("Opened"), 1);
    assert_eq!(world.global::<i64>("Closed"), 1);
    // A forgotten resource lets go of its page's callbacks.
    world.server.stop("hud").unwrap();
    world.frames(1);
    assert!(world.pages.contains(&Page::Release {
        resource: "hud".into()
    }));
    assert!(!world.game.takes("hud", "close"));
}

#[test]
fn a_run_for_everyone_reaches_players_who_join_later_and_leaving_fails_a_run() {
    let mut world = World::new(
        r#"
        local Marker = InGameFunction(function(colour) while true do Thread.Wait(100) end end)
        Everyone = Marker:RunForAll('red')
        Thread.Create(function()
            local ok, why = pcall(function() return Marker:Run(1, 'blue'):Await() end)
            Left = why
        end)
        Missing = select(2, pcall(function() return Marker:Run(5):Await() end))
        "#,
    );
    world.frames(2);
    assert_eq!(world.game.spaces["hud"].runs.len(), 2);
    world.server.player_joined(2);
    world.server.set_players(&[listed(1), listed(2)]);
    let later = world.frame(Keys::default());
    assert!(
        later
            .iter()
            .any(|o| matches!(o, Outbound::Define { target: 2, .. })),
        "{later:?}"
    );
    assert!(later.iter().any(|o| matches!(
        o,
        Outbound::Run { player: 2, args, .. } if args == &[json!("red")]
    )));
    world.server.player_left(1);
    world.frames(2);
    let left: String = world.global("Left");
    assert!(left.contains("player 1 left"), "{left}");
    // Not a thread: a player who is not there fails the task at once, and await says so.
    let missing: String = world.global("Missing");
    assert!(
        missing.contains("player 5 is not in the server"),
        "{missing}"
    );
}

#[test]
fn definitions_are_checked_where_they_are_written() {
    let mut server = Runtime::new();
    let error = server
        .start(&bundle(
            "hud",
            "local limit = 3\nlocal F = InGameFunction(function() return limit end)\n",
        ))
        .unwrap_err()
        .to_string();
    assert!(error.contains("hud/server.lua:2"), "{error}");
    assert!(error.contains("`limit`"), "{error}");
    server
        .start(
            &bundle(
                "late",
                "F = InGameFunction(function() return Config.value, Native.Entity.GET_ENTITY_COORDS(0) end)\n\
                 Thread.Create(function() Late = tostring(select(2, pcall(InGameFunction, function() end))) end)\n",
            ))
        .unwrap();
    server.tick(Duration::from_millis(1), Duration::from_millis(50));
    let late: String = server.resources["late"]
        .vm
        .lua
        .globals()
        .get("Late")
        .unwrap();
    assert!(late.contains("while the resource loads"), "{late}");
    let warnings: Vec<String> = server
        .drain()
        .into_iter()
        .filter_map(|o| match o {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("`Config`"), "{warnings:?}");
}

#[test]
fn a_function_that_spins_or_eats_memory_fails_and_the_game_goes_on() {
    let mut world = World::new(
        r#"
        local Spin = InGameFunction(function() while true do end end)
        local Eat = InGameFunction(function()
            local t = {}
            pcall(function() while true do t[#t + 1] = ('x'):rep(65536) .. #t end end)
            return 'survived'
        end)
        local Pattern = InGameFunction(function()
            return ('a'):rep(30000):find('a*a*a*a*b')
        end)
        local Fine = InGameFunction(function() Thread.Wait(0) return 'fine' end)
        Thread.Create(function()
            Spun = select(2, pcall(function() return Spin:Run(1):Await() end))
            Ate = select(2, pcall(function() return Eat:Run(1):Await() end))
            Matched = select(2, pcall(function() return Pattern:Run(1):Await() end))
            Finished = Fine:Run(1):Await()
        end)
        "#,
    );
    let started = Instant::now();
    world.frames(12);
    assert!(started.elapsed() < Duration::from_secs(5));
    let spun: String = world.global("Spun");
    assert!(spun.contains("instruction limit"), "{spun}");
    let ate: String = world.global("Ate");
    assert!(ate.contains("memory"), "{ate}");
    let matched: String = world.global("Matched");
    assert!(matched.contains("instruction limit"), "{matched}");
    assert_eq!(world.global::<String>("Finished"), "fine");
}

#[test]
fn the_built_in_preload_and_controls_call_their_natives() {
    let mut world = World::new(
        r#"
        Thread.Create(function()
            local player = Player.Get(1)
            Loaded = player:Preload({ models = { 123, 'airbus' } }):Await()
            local controls = player:DisableControls({ 'INPUT_ATTACK' })
            Thread.Wait(40)
            controls:Cancel()
        end)
        "#,
    );
    world.frames(8);
    assert!(world.global::<bool>("Loaded"));
    let calls = world.natives.calls.lock().unwrap().clone();
    assert!(calls.contains(&("REQUEST_MODEL".to_owned(), vec![json!(123), json!(false)])));
    // A name is the model's 64-bit key, not its 32-bit hash.
    let airbus = json!(0xEEBA_E6AD_3830_E800u64 as i64);
    assert!(calls.contains(&("REQUEST_MODEL".to_owned(), vec![airbus, json!(false)])));
    let disabled = calls
        .iter()
        .filter(|(name, _)| name == "DISABLE_CONTROL_ACTION")
        .count();
    // Every frame until it was cancelled, and not after.
    assert!((1..8).contains(&disabled), "{disabled}");
    assert!(world.game.spaces["hud"].runs.is_empty());
}

#[test]
fn the_scripting_api_runs_a_function_with_natives_vectors_and_a_player_as_its_ped() {
    let mut world = World::new(
        r#"
        local Health = InGameFunction(function(player, extra, at)
            local ped = Native.Player.PLAYER_PED_ID()
            Thread.Wait(0)
            local health = Native.Entity.GET_ENTITY_HEALTH(player)
            Server.Report({ at = at + Vector3(0, 0, 1), same = ped == player, missing = extra.gone == nil })
            return health + extra.add, at, Resource.Name, Timer.Now() > 0, Key.IsDown('E'), Json.Encode({ 1 })
        end)
        local Leaky = InGameFunction(function() return Native.Player.PLAYER_PED_ID() end)
        local Wrong = InGameFunction(function() return Native.Ped.SET_PED_ARMOR(0, 1) end)
        Timer.After(0, function()
            local player = Player.Get(1)
            local task = Health:Run(player, player, { add = 50 }, Vector3(1, 2, 3))
            task:OnReport(function(data)
                Thread.Wait(10)
                Reported = data
            end)
            Result, Where, Name, Ticking, Down, Encoded = task:Await()
            Owner = task.Player == player and task:GetState()
            Leak = select(2, pcall(function() return Leaky:Run(player):Await() end))
            Mistake = select(2, pcall(function() return Wrong:Run(1):Await() end))
            Reserved = select(2, pcall(function() return Health:Run(player, { ['romevi:player'] = 1 }) end))
        end)
        "#,
    );
    world.frames(12);
    // The two runs that failed in the game are on the console; nothing else is.
    let errors = world.errors();
    assert_eq!(errors.len(), 2, "{errors:?} {:?}", world.logs);
    assert_eq!(world.global::<i64>("Result"), 200);
    let lua = &world.server.resources["hud"].vm.lua;
    let check = |code: &str| {
        assert!(lua.load(code).eval::<bool>().unwrap(), "{code}");
    };
    check("return Where == Vector3(1, 2, 3)");
    check("return Reported.at == Vector3(1, 2, 4) and Reported.same and Reported.missing");
    check("return Name == 'hud' and Ticking and Down == false and Encoded == '[1]'");
    check("return Owner == 'resolved'");
    let leak: String = world.global("Leak");
    assert!(
        leak.contains("a handle means nothing outside this game"),
        "{leak}"
    );
    let mistake: String = world.global("Mistake");
    assert!(
        mistake.contains(
            "hud/server.lua:10: Native.Ped has no SET_PED_ARMOR. Did you mean SET_PED_ARMOUR?"
        ),
        "{mistake}"
    );
    let reserved: String = world.global("Reserved");
    assert!(
        reserved.contains("'romevi:player' is ROME VI's own"),
        "{reserved}"
    );
    // The player arrived as their ped: the native got the game's entity 7.
    let calls = world.natives.calls.lock().unwrap().clone();
    assert!(calls.contains(&(
        "GET_ENTITY_HEALTH".to_owned(),
        vec![json!(format!("{:032X}", 7))]
    )));
}

#[test]
fn the_scripting_api_s_groups_messages_reports_and_key_hooks() {
    let mut world = World::new(
        r#"
        local Counter = InGameFunction(function(step)
            local total = 0
            Server.OnMessage(function(data) total = total + data.add * step end)
            while true do
                if total >= 3 then
                    Server.Report({ total = total })
                    total = 0
                end
                Thread.Wait(0)
            end
        end)
        Reports = {}
        Group = Counter:RunForAll(1)
        Group:OnReport(function(player, data) Reports[#Reports + 1] = player.Id * 100 + data.total end)
        Pressed, Released = 0, 0
        Key.OnPressed('E', function(player)
            Thread.Wait(5)
            Pressed = Pressed + player.Id
        end)
        Key.OnReleased(0x45, function(player) Released = Released + player.Id end)
        Timer.After(30, function()
            Group:Send({ add = 2 })
            Thread.Wait(50)
            Group:GetTask(Player.Get(1)):Send({ add = 1 })
            Thread.Wait(50)
            Cancelled = { Group:Cancel(), Group:Cancel(), Group:GetTask(1) == nil }
        end)
        "#,
    );
    world.frames(4);
    let press = |held: &[u32], pressed: &[u32], released: &[u32]| Keys {
        held: held.to_vec(),
        pressed: pressed.to_vec(),
        released: released.to_vec(),
    };
    world.frame(press(&[0x45], &[0x45], &[]));
    world.frame(press(&[], &[], &[0x45]));
    world.frames(16);
    let reports: Vec<i64> = world.global("Reports");
    assert_eq!(reports, [103]);
    assert_eq!(world.global::<i64>("Pressed"), 1);
    assert_eq!(world.global::<i64>("Released"), 1);
    let cancelled: Vec<bool> = world.global("Cancelled");
    assert_eq!(cancelled, [true, false, true]);
    // Only the key's watcher is left in the game.
    assert_eq!(world.game.spaces["hud"].runs.len(), 1);
    assert!(world.errors().is_empty());
}

/// A server's keys as `Key.OnPressed` watches them, in a game whose frames are sometimes too
/// full for the watchers to run, beside a function that reports as often as the game lets it.
#[test]
fn a_press_is_reported_once_even_in_a_frame_the_watchers_missed_or_past_the_report_rate() {
    let mut world = World::new(
        r#"
        Presses, Releases = {}, {}
        for _, key in ipairs({ 'F1', '1', '2', '3', '4', 'X', 'Z', 'F9', 'F11' }) do
            Presses[key], Releases[key] = 0, 0
            Key.OnPressed(key, function() Presses[key] = Presses[key] + 1 end)
            Key.OnReleased(key, function() Releases[key] = Releases[key] + 1 end)
        end
        local Chatty = InGameFunction(function()
            while true do
                Server.Report(1)
                Thread.Wait(0)
            end
        end)
        Timer.After(0, function() Chatty:Run(1) end)
        "#,
    );
    world.frames(4);
    let keys = |held: &[u32], pressed: &[u32], released: &[u32]| Keys {
        held: held.to_vec(),
        pressed: pressed.to_vec(),
        released: released.to_vec(),
    };
    // F1 and F11 go down and up in two frames in which no in-game function gets to run.
    world.budget = Duration::ZERO;
    world.frame(keys(&[0x70, 0x7A], &[0x70, 0x7A], &[]));
    world.frame(keys(&[], &[], &[0x70, 0x7A]));
    // F9 is tapped within one frame (down and up between two of the game's frames).
    world.budget = Duration::from_millis(50);
    world.frame(keys(&[], &[0x78], &[0x78]));
    // The reports wait their turn behind the chatty function's.
    world.frames(150);
    let count =
        |table: &str, key: &str| -> i64 { world.global::<mlua::Table>(table).get(key).unwrap() };
    for key in ["F1", "F11", "F9"] {
        assert_eq!(
            (count("Presses", key), count("Releases", key)),
            (1, 1),
            "{key}: {:?}",
            world.logs
        );
    }
    for key in ["1", "2", "3", "4", "X", "Z"] {
        assert_eq!((count("Presses", key), count("Releases", key)), (0, 0));
    }
    assert!(world.errors().is_empty());
}

/// A menu as servers make them: F1 opens it (its page takes the keyboard and mouse), the page's
/// Escape closes it through a callback. Taps of every length, from one inside a frame to six
/// frames, close together or apart, each reach the handler once: from the game's keys to the
/// server's hook nothing is lost. Holding Escape tells the resource with `Nui.OnFocusLost`.
#[test]
fn every_press_of_a_menu_s_key_reaches_the_server_and_a_focus_taken_back_is_heard() {
    let mut world = World::new(
        r#"
        Opened, Closed, Lost = 0, 0, 0
        Key.OnPressed('F1', function(player)
            Opened = Opened + 1
            Nui.SetFocus(player, true, true)
        end)
        Nui.OnCallback('close', function(player)
            Closed = Closed + 1
            Nui.SetFocus(player, false, false)
            return true
        end)
        Nui.OnFocusLost(function(player)
            Lost = Lost + player.Id
        end)
        "#,
    );
    world.frames(4);
    const F1: u32 = 0x70;
    let keys = |held: &[u32], pressed: &[u32], released: &[u32]| Keys {
        held: held.to_vec(),
        pressed: pressed.to_vec(),
        released: released.to_vec(),
    };
    // Whether the page has the focus, as the game hears it from the server.
    let mut focused = false;
    let frame = |world: &mut World, keys: Keys, focused: &mut bool| {
        for outbound in world.frame(keys) {
            if let Outbound::NuiFocus { focus, .. } = outbound {
                *focused = focus;
            }
        }
    };
    const TAPS: usize = 42;
    for tap in 0..TAPS {
        // The menu is up: the player closes it with Escape a few frames later (the page's
        // callback), and the game has no key until the server lets go.
        let mut waited = 0;
        while focused {
            if waited == 2 {
                world
                    .server
                    .nui_hook("hud", "close", (1, tap as u64), &json!(null));
            }
            frame(&mut world, Keys::default(), &mut focused);
            waited += 1;
            assert!(waited < 30, "the menu never closed: {:?}", world.logs);
        }
        match tap % 7 {
            // Down and up between two of the game's frames.
            0 => frame(&mut world, keys(&[], &[F1], &[F1]), &mut focused),
            length => {
                frame(&mut world, keys(&[F1], &[F1], &[]), &mut focused);
                for _ in 1..length {
                    frame(&mut world, keys(&[F1], &[], &[]), &mut focused);
                }
                frame(&mut world, keys(&[], &[], &[F1]), &mut focused);
            }
        }
        for _ in 0..tap % 4 {
            frame(&mut world, Keys::default(), &mut focused);
        }
    }
    world.frames(20);
    assert_eq!(
        world.global::<i64>("Opened"),
        TAPS as i64,
        "{:?}",
        world.logs
    );
    // Taps that came before the server's focus did were all heard; every menu was closed.
    assert!(world.global::<i64>("Closed") >= 1);
    // The player held Escape: only the resource whose page it was hears it.
    world.server.nui_released("hud", 1);
    world.server.nui_released("chat", 1);
    assert_eq!(world.global::<i64>("Lost"), 1);
    assert!(world.errors().is_empty());
}

#[test]
fn the_scripting_api_s_own_functions_preload_and_disable_controls() {
    let mut world = World::new(
        r#"
        Timer.After(0, function()
            local player = Player.Get(1)
            Loaded = { player:Preload({ models = { 'airbus' } }):Await() }
            local controls = player:DisableControls({ 'INPUT_ATTACK' })
            Thread.Wait(40)
            Stopped = { controls:Cancel(), controls:Cancel(), controls:GetState() }
            Wrong = select(2, pcall(function() return player:Preload({ model = 'adder' }) end))
        end)
        "#,
    );
    world.frames(10);
    let errors = world.errors();
    assert!(errors.is_empty(), "{errors:?} {:?}", world.logs);
    let loaded: Vec<bool> = world.global("Loaded");
    assert_eq!(loaded, [true]);
    let lua = &world.server.resources["hud"].vm.lua;
    assert!(
        lua.load("return Stopped[1] == true and Stopped[2] == false and Stopped[3] == 'rejected'")
            .eval::<bool>()
            .unwrap()
    );
    let wrong: String = world.global("Wrong");
    assert!(wrong.contains("has no field 'model'"), "{wrong}");
    let calls = world.natives.calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|(name, _)| name == "DISABLE_CONTROL_ACTION")
    );
    assert!(world.game.spaces["hud"].runs.is_empty());
}

#[test]
fn the_scripting_api_s_page_and_keys_inside_a_function() {
    let mut world = World::new(
        r#"
        local Menu = InGameFunction(function()
            Nui.OnCallback('close', function(data) return { closed = data.why, at = Vector2(1, 2) } end)
            Nui.Send({ open = true })
            Nui.SetFocus(true, true)
            while not Key.WasPressed('E') do Thread.Wait(0) end
            local bad = pcall(Key.IsDown, 'NOPE')
            return Key.IsDown('e'), Key.WasReleased('E'), bad
        end)
        Timer.After(0, function() Keys = { Menu:Run(1):Await() } end)
        "#,
    );
    world.frames(3);
    assert!(world.pages.contains(&Page::Message {
        resource: "hud".into(),
        data: json!({"open": true}),
    }));
    assert!(world.pages.contains(&Page::Focus {
        resource: "hud".into(),
        focus: true,
        cursor: true,
    }));
    assert!(world.game.takes("hud", "close"));
    world
        .game
        .callback("hud", "close", 4, &json!({"why": "done"}));
    assert!(world.game.take().pages.contains(&Page::Reply {
        id: 4,
        status: 200,
        body: json!({"closed": "done", "at": {"x": 1.0, "y": 2.0}}),
    }));
    world.frame(Keys {
        held: vec![0x45],
        pressed: vec![0x45],
        released: vec![],
    });
    world.frames(3);
    let keys: Vec<bool> = world.global("Keys");
    assert_eq!(keys, [true, false, false]);
    assert!(world.errors().is_empty());
}

/// An in-game function the server script keeps in a global is a plain function of that name in
/// the game: the resource's other in-game functions call it there. A global one of them sets in
/// the game is there for the others (SCRIPT-API.md 5.2).
#[test]
fn in_game_functions_call_each_other_by_their_global_names() {
    let mut world = World::new(
        r#"
        Double = InGameFunction(function(n) return n * 2 end)
        local Count = InGameFunction(function(n)
            Seen = (Seen or 0) + 1
            Thread.Wait(0)
            return Double(n) + Seen, type(Double)
        end)
        local Read = InGameFunction(function()
            Thread.Wait(0)
            return Seen
        end)
        Thread.Create(function()
            Result, Kind = Count:Run(1, 20):Await()
            Later = Read:Run(1):Await()
        end)
        "#,
    );
    world.frames(16);
    assert!(world.errors().is_empty());
    assert_eq!(world.global::<i64>("Result"), 41);
    assert_eq!(world.global::<String>("Kind"), "function");
    assert_eq!(world.global::<i64>("Later"), 1);
    assert!(
        !world.logs.iter().any(|log| log.contains("warning")),
        "{:?}",
        world.logs
    );
}

#[test]
fn an_outfit_item_above_2_53_reaches_the_game_unchanged_from_an_in_game_function() {
    // Given by the server to the run, and made in the game: both reach the native's cells whole.
    let mut world = World::new(
        r#"
        local Dress = InGameFunction(function(item)
            Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, item)
            Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, (0x44E21C90 << 32) | 0x1234ABCD)
        end)
        Timer.After(0, function()
            Done = Dress:Run(Player.Get(1), (0x44E21C90 << 32) | 0x1234ABCD):Await() == nil
        end)
        "#,
    );
    world.frames(8);
    assert!(world.errors().is_empty(), "{:?}", world.logs);
    let item = (0x44E2_1C90u64 << 32) | 0x1234_ABCD;
    let calls = world.natives.calls.lock().unwrap().clone();
    let inserts: Vec<_> = calls
        .into_iter()
        .filter(|(name, _)| name == "_INSERT_OUTFIT_COLLECTION_ITEM")
        .collect();
    assert_eq!(inserts.len(), 2, "{inserts:?}");
    let native = romevi_natives::table()
        .find("_INSERT_OUTFIT_COLLECTION_ITEM")
        .unwrap();
    let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
    for (_, args) in inserts {
        // The way into the game is JSON (`romevi_script_plugin::native`).
        let args: Vec<serde_json::Value> =
            serde_json::from_slice(&serde_json::to_vec(&args).unwrap()).unwrap();
        let call = romevi_natives::marshal(native, &args, &mut scratch).unwrap();
        assert_eq!(call.cells(), [3, item]);
    }
}

#[path = "dui_tests.rs"]
mod dui_tests;
#[path = "mapprop_tests.rs"]
mod mapprop_tests;
#[path = "struct_tests.rs"]
mod struct_tests;

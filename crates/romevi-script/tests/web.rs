// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Web, pages, presence and profiles in the new API (docs/design/SCRIPT-API.md, stream 3d), as
//! resources use them: real resources started in a runtime, ticked by hand.
//!
//! `Player.Get(id)` finds only the players the runtime was told of (`set_players`), and only
//! running resources are told: the tests list them after the resources start, as the server does.
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']\npermissions = { email = 'Receipts', about = 'A card' }"
                .to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn started(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        runtime.start(&bundle(name, script)).unwrap();
    }
    runtime
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("Player{id}"),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

fn printed(out: &[Outbound]) -> Vec<String> {
    out.iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(100));
}

fn clean(runtime: &Runtime) {
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

/// A small HTTP server on 127.0.0.1; its address.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            thread::spawn(move || {
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut received = Vec::new();
                let mut chunk = [0u8; 4096];
                let head_end = loop {
                    if let Some(at) = received.windows(4).position(|w| w == b"\r\n\r\n") {
                        break at + 4;
                    }
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => received.extend_from_slice(&chunk[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&received[..head_end]).into_owned();
                let mut lines = head.lines();
                let mut first = lines.next().unwrap_or_default().split(' ');
                let (method, path) = (
                    first.next().unwrap_or_default().to_owned(),
                    first.next().unwrap_or_default().to_owned(),
                );
                let headers: BTreeMap<String, String> = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
                    .collect();
                let length: usize = headers
                    .get("content-length")
                    .and_then(|l| l.parse().ok())
                    .unwrap_or(0);
                while received.len() < head_end + length {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => received.extend_from_slice(&chunk[..n]),
                    }
                }
                let body = String::from_utf8_lossy(&received[head_end..]).into_owned();
                let (status, extra, text) = match path.as_str() {
                    "/hello" => (
                        "200 OK",
                        "X-Test: one\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\n",
                        format!("hi {}", headers.get("x-token").map_or("-", String::as_str)),
                    ),
                    "/echo" => (
                        "200 OK",
                        "",
                        format!(
                            "{method} {} {body}",
                            headers.get("content-type").map_or("-", String::as_str)
                        ),
                    ),
                    "/missing" => ("404 Not Found", "", "nope".to_owned()),
                    "/redirect" => ("302 Found", "Location: /hello\r\n", String::new()),
                    _ => ("500 Internal Server Error", "", "what".to_owned()),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{text}",
                    text.len()
                );
            });
        }
    });
    base
}

#[test]
fn http_is_awaited_inside_a_hook_and_keeps_the_body_of_a_failure() {
    let base = serve();
    let mut runtime = started(&[(
        "web",
        r#"
        Event.On('web:go', function(base)
            local got = Http.Get(base .. '/hello', { ['X-Token'] = 'abc' }):Await()
            print(('get %d %s %s %s %s %d'):format(got.status, tostring(got.ok), got.body,
                got.headers['X-Test'], got.headers['x-test'], #got.headers['set-cookie']))
            local missing = Http.Get(base .. '/missing'):Await()
            print(('missing %d %s %s %s'):format(missing.status, tostring(missing.ok), missing.body,
                tostring(missing.error)))
            print('post ' .. Http.Post(base .. '/echo', { a = 1 }):Await().body)
            print('typed ' .. Http.Post(base .. '/echo', 'raw', { ['content-type'] = 'text/plain' }):Await().body)
            local put = Http.Request({ url = base .. '/echo', method = 'put', body = { b = true } }):Await()
            print('request ' .. put.body)
            local moved = Http.Request({ url = base .. '/redirect', followRedirects = false }):Await()
            print(('redirect %d %s'):format(moved.status, moved.headers.location))
            print('followed ' .. Http.Get(base .. '/redirect'):Await().body)
            local none = Http.Get('http://nothing.invalid/'):Await()
            print(('none %d %s %s'):format(none.status, tostring(none.body), tostring(none.error ~= nil)))
        end)
        local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
        try(function() Http.Get('ftp://example.com/') end)
        try(function() Http.Request({ url = 'http://example.com/', methd = 'GET' }) end)
        try(function() Http.Post('http://example.com/', 5) end)
        try(function() Http.Get('http://example.com/', { ['X-Bad'] = {} }) end)
        "#,
    )]);
    let errors = printed(&runtime.drain());
    let expected = [
        "Http.Get: only http:// and https:// URLs can be requested",
        "Http.Request options has no 'methd'. Did you mean 'method'?",
        "Http.Post: the body is a string or a table, not a number",
        "Http.Get: header 'X-Bad' is a string or a number, not a table",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:#?}");
    for (line, text) in errors.iter().zip(expected) {
        assert!(
            line.starts_with("web/main.lua:") && line.ends_with(text),
            "{line}\nshould end with\n{text}"
        );
    }
    runtime.fire("event web:go", &[json!(base)]);
    let started = Instant::now();
    let mut log = Vec::new();
    while log.len() < 8 && started.elapsed() < Duration::from_secs(20) {
        runtime.tick(started.elapsed(), Duration::from_millis(50));
        log.extend(printed(&runtime.drain()));
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        log,
        [
            "get 200 true hi abc one one 2",
            "missing 404 false nope nil",
            "post POST application/json {\"a\":1}",
            "typed POST text/plain raw",
            "request PUT application/json {\"b\":true}",
            "redirect 302 /hello",
            "followed hi -",
            "none 0 nil true",
        ]
    );
    clean(&runtime);
}

#[test]
fn a_profile_is_a_promise_of_what_is_shared_and_refused() {
    let mut runtime = started(&[(
        "greeter",
        r#"
        Event.On('greeter:ask', function(id)
            local player = Player.Get(id)
            local profile = player:GetProfile({ 'email', 'username', 'avatar', 'username' }):Await()
            print(('shared %s %s %d %s'):format(profile.shared.username, profile.shared.avatar,
                #profile.refused, profile.refused[1]))
            local ok, why = pcall(function() return player:GetProfile('about'):Await() end)
            print(('rejected %s %s'):format(tostring(ok), why))
        end)
        local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
        Event.On('greeter:try', function(id)
            local player = Player.Get(id)
            try(function() player:GetProfile({ 'emial' }) end)
            try(function() player:GetProfile({}) end)
            try(function() player:GetProfile(5) end)
            try(function() Player.GetProfile(player, 'email') end)
            try(function() player.GetProfile('email') end)
        end)
        "#,
    )]);
    // Player.Get finds only connected players.
    runtime.set_players(&[player(3)]);
    runtime.fire("event greeter:try", &[json!(3)]);
    tick(&mut runtime, 10);
    let errors = printed(&runtime.drain());
    let expected = [
        "A profile has no 'emial'. Did you mean 'email'?",
        "player:GetProfile: ask for one or more of avatar, username, nickname, email, about",
        "player:GetProfile: argument 1 (fields) must be a list of field names, such as { 'username' }, not number",
        "Player.GetProfile: call it on a player, with a colon: player:GetProfile(...)",
        "Player.GetProfile: call it on a player, with a colon: player:GetProfile(...)",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:#?}");
    for (line, text) in errors.iter().zip(expected) {
        assert!(line.ends_with(text), "{line}\nshould end with\n{text}");
    }
    runtime.fire("event greeter:ask", &[json!(3)]);
    let asked = |runtime: &mut Runtime| -> Vec<(u64, u64, Vec<String>)> {
        runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Profile {
                    player,
                    id,
                    fields,
                    resource,
                } => {
                    assert_eq!(resource, "greeter");
                    Some((player, id, fields))
                }
                _ => None,
            })
            .collect()
    };
    let calls = asked(&mut runtime);
    assert_eq!(calls.len(), 1);
    let (who, id, fields) = calls[0].clone();
    assert_eq!(who, 3);
    assert_eq!(fields, ["avatar", "username", "email"]);
    // The portal's answer: what it shares; the rest is refused.
    let shared = json!({ "username": "ana", "avatar": "" });
    assert!(runtime.profile_result(3, id, shared.as_object().unwrap()));
    tick(&mut runtime, 10);
    let out = runtime.drain();
    assert_eq!(printed(&out), ["shared ana  1 email"]);
    // The next call: the portal could not be reached, so the promise rejects.
    let (_, second, fields) = out
        .iter()
        .find_map(|out| match out {
            Outbound::Profile {
                player, id, fields, ..
            } => Some((*player, *id, fields.clone())),
            _ => None,
        })
        .unwrap();
    assert_eq!(fields, ["about"]);
    assert!(runtime.profile_unreachable(3, second, "the portal is unreachable: timed out"));
    assert!(!runtime.profile_unreachable(3, second, "twice"));
    tick(&mut runtime, 20);
    assert_eq!(
        printed(&runtime.drain()),
        ["rejected false the portal is unreachable: timed out"]
    );
    clean(&runtime);
}

fn replies(out: &[Outbound]) -> Vec<(u64, u64, u16, serde_json::Value)> {
    out.iter()
        .filter_map(|out| match out {
            Outbound::NuiReply {
                player,
                id,
                status,
                body,
                ..
            } => Some((*player, *id, *status, body.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn page_messages_go_both_ways() {
    let mut runtime = started(&[
        (
            "hud",
            r#"
            Nui.OnCallback('buy', function(player, data)
                Nui.Send(player, { bought = data.item, by = player.Id })
                Nui.SetFocus(player, false)
                Thread.Wait(10)
                return { item = data.item, at = Vector3(1, 2, 3) }
            end)
            Nui.OnCallback('nothing', function() end)
            Nui.OnCallback('broken', function() error('boom', 0) end)
            Nui.OnCallback('object', function(player) return { player } end)
            local handler = Nui.OnCallback('gone', function() return 'never' end)
            handler:Remove()
            Event.On('hud:all', function()
                Nui.SendAll({ text = 'hello' })
                print(tostring(Nui.Send(9, 'x')) .. ' ' .. tostring(Nui.SetFocus(9, true)) .. ' '
                    .. tostring(Nui.Send(Player.Get(3), 'to three')) .. ' '
                    .. tostring(Nui.SetFocus(3, true, true)))
            end)
            local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
            try(function() Nui.OnCallback('bad name', function() end) end)
            try(function() Nui.OnCallback('x') end)
            try(function() Nui.Send(0, {}) end)
            try(function() Nui.Send(3, { Promise.New() }) end)
            try(function() Nui.Send(3, string.rep('x', 300 * 1024)) end)
            "#,
        ),
        // Another resource's handler of the same name hears only its own page.
        (
            "other",
            "Nui.OnCallback('buy', function() print('other heard') return 'other' end)",
        ),
    ]);
    let errors = printed(&runtime.drain());
    let expected = [
        "Nui.OnCallback: 'bad name' cannot be a callback's name: 1 to 64 letters, digits, `_`, `-`, `.`, `:` or `/`",
        "Nui.OnCallback: argument 2 (handler) must be a function, not nothing",
        "Nui.Send: argument 1 (player) must be a Player or a player's id, not 0",
        "Nui.Send: a Promise is not JSON; send what you need of it, such as its id",
        "Nui.Send: the data is too large: at most 256 KiB as JSON",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:#?}");
    for (line, text) in errors.iter().zip(expected) {
        assert!(
            line.starts_with("hud/main.lua:") && line.ends_with(text),
            "{line}\nshould end with\n{text}"
        );
    }
    runtime.set_players(&[player(3)]);

    // The page calls; the handler talks to the page, waits, then answers.
    runtime.nui_callback("hud", "buy", (3, 11), &json!({"item": "water"}));
    let out = runtime.drain();
    assert!(
        matches!(&out[0], Outbound::NuiMessage { target: 3, resource, data }
        if resource == "hud" && *data == json!({"bought": "water", "by": 3}))
    );
    assert!(matches!(
        &out[1],
        Outbound::NuiFocus {
            target: 3,
            focus: false,
            cursor: false,
            ..
        }
    ));
    assert!(replies(&out).is_empty());
    tick(&mut runtime, 10);
    assert_eq!(
        replies(&runtime.drain()),
        [(
            3,
            11,
            200,
            json!({"item": "water", "at": {"x": 1.0, "y": 2.0, "z": 3.0}})
        )]
    );

    runtime.nui_callback("hud", "nothing", (3, 12), &json!(null));
    runtime.nui_callback("hud", "broken", (3, 13), &json!(null));
    runtime.nui_callback("hud", "object", (3, 14), &json!(null));
    runtime.nui_callback("hud", "gone", (3, 15), &json!(null));
    let answered = replies(&runtime.drain());
    assert_eq!(
        answered,
        [
            (3, 12, 200, json!(null)),
            (3, 13, 500, json!({"error": "the callback failed"})),
            (3, 14, 500, json!({"error": "the callback failed"})),
            (3, 15, 404, json!({"error": "no such callback"})),
        ]
    );
    assert_eq!(runtime.errors.len(), 2, "{:#?}", runtime.errors);
    assert!(runtime.errors[0].contains("boom"));
    assert!(
        runtime.errors[1].contains("Nui.OnCallback 'object': the answer a Player is not JSON"),
        "{}",
        runtime.errors[1]
    );
    runtime.errors.clear();

    // The other resource answers its own page.
    runtime.nui_callback("other", "buy", (3, 17), &json!(null));
    let out = runtime.drain();
    assert_eq!(printed(&out), ["other heard"]);
    assert_eq!(replies(&out), [(3, 17, 200, json!("other"))]);

    // To everyone, and to a player who is not here.
    runtime.fire("event hud:all", &[]);
    let out = runtime.drain();
    assert!(
        matches!(&out[0], Outbound::NuiMessage { target: -1, data, .. }
        if *data == json!({"text": "hello"}))
    );
    assert!(
        matches!(&out[1], Outbound::NuiMessage { target: 3, data, .. }
        if *data == json!("to three"))
    );
    assert!(matches!(
        &out[2],
        Outbound::NuiFocus {
            target: 3,
            focus: true,
            cursor: true,
            ..
        }
    ));
    assert_eq!(printed(&out), ["false false true true"]);
    clean(&runtime);
}

#[test]
fn a_presence_is_one_table_for_a_player_or_everyone() {
    let mut runtime = started(&[(
        "status",
        r#"
        Event.On('status:set', function(id)
            Discord.SetDefaultPresence({
                details = 'Vice City',
                buttons = { { label = 'Join', url = 'https://discord.gg/example' } },
            })
            print(tostring(Discord.SetPresence(Player.Get(id), { state = 'Downtown', largeImage = 'map' })))
            print(tostring(Discord.SetPresence(9, { state = 'Nowhere' })))
        end)
        Event.On('status:clear', function(id)
            print(tostring(Discord.ClearPresence(id)))
        end)
        Event.On('status:none', function() Discord.ClearDefaultPresence() end)
        local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
        try(function() Discord.SetDefaultPresence({ detials = 'x' }) end)
        try(function() Discord.SetDefaultPresence({ details = 'x' }) end)
        try(function() Discord.SetDefaultPresence({ buttons = { { label = 'Go', url = 'http://a.com' } } }) end)
        try(function() Discord.SetDefaultPresence({ appId = 12 }) end)
        try(function() Discord.SetPresence(3) end)
        "#,
    )]);
    let errors = printed(&runtime.drain());
    let expected = [
        "A presence has no 'detials'. Did you mean 'details'?",
        "Discord.SetDefaultPresence: details: a text is 2 to 128 characters without control characters",
        "Discord.SetDefaultPresence: buttons: a button's address starts with https:// and is at most 512 characters, without spaces or quotes",
        "Discord.SetDefaultPresence: appId is a string, not a number",
        "Discord.SetPresence: argument 2 (presence) must be a table, not nothing",
    ];
    assert_eq!(errors.len(), expected.len(), "{errors:#?}");
    for (line, text) in errors.iter().zip(expected) {
        assert!(line.ends_with(text), "{line}\nshould end with\n{text}");
    }
    runtime.set_players(&[player(3)]);
    runtime.fire("event status:set", &[json!(3)]);
    assert_eq!(printed(&runtime.drain()), ["true", "false"]);
    assert_eq!(
        runtime.presence(3).unwrap().to_json(),
        json!({
            "details": "Vice City",
            "state": "Downtown",
            "large_image": "map",
            "buttons": [{ "label": "Join", "url": "https://discord.gg/example" }],
        })
    );
    runtime.fire("event status:clear", &[json!(3)]);
    assert_eq!(printed(&runtime.drain()), ["true"]);
    assert_eq!(
        runtime.presence(3).unwrap().to_json(),
        json!({
            "details": "Vice City",
            "buttons": [{ "label": "Join", "url": "https://discord.gg/example" }],
        })
    );
    runtime.fire("event status:none", &[]);
    assert!(runtime.presence(3).is_none());
    clean(&runtime);
}

/// `Nui.SetFocus(player, false, true)` gives the page the mouse alone; `(player, false)` gives
/// everything back. A stopped resource's wish for the mouse does not go out.
#[test]
fn a_page_may_be_given_the_mouse_alone_and_a_stop_takes_that_wish_back() {
    let mut runtime = started(&[(
        "map",
        r#"
            Event.On('map:point', function() Nui.SetFocus(3, false, true) end)
            Event.On('map:done', function() Nui.SetFocus(3, false) end)
        "#,
    )]);
    runtime.set_players(&[player(3)]);
    runtime.drain();
    let focus = |out: &[Outbound]| -> Vec<(bool, bool)> {
        out.iter()
            .filter_map(|out| match out {
                Outbound::NuiFocus { focus, cursor, .. } => Some((*focus, *cursor)),
                _ => None,
            })
            .collect()
    };
    runtime.fire("event map:point", &[]);
    runtime.fire("event map:done", &[]);
    assert_eq!(focus(&runtime.drain()), [(false, true), (false, false)]);
    runtime.fire("event map:point", &[]);
    runtime.stop("map").unwrap();
    runtime.drop_focus("map");
    assert!(focus(&runtime.drain()).is_empty());
    clean(&runtime);
}

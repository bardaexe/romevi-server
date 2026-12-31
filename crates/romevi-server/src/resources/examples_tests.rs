// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every example resource the package ships (`examples/resources/[examples]`) starts in the
//! resource host, all at once and with a server's world, without an error; a player joins and
//! leaves them, and they stop cleanly. Each is written in the scripting API only: its manifest
//! lists `scripts`, and its page talks through the page's `Nui` object.
use super::host::Host;
use romevi_script::ScriptPlayer;
use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources")
}

/// The example resources, by name.
fn names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("[examples]"))
        .unwrap()
        .flatten()
        .filter(|entry| {
            let manifest = romevi_script::manifest::find(|name| entry.path().join(name).is_file());
            manifest.expect("one manifest").is_some()
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every file of a folder, recursively.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([-990.0, -2700.0, 20.0]),
        admin: false,
        account: Some(format!("acc{id}")),
        dead: Some(false),
        health: Some(200.0),
    }
}

#[test]
fn every_example_resource_starts_without_an_error_or_a_warning() {
    let root = examples();
    let names = names(&root);
    assert_eq!(
        names,
        [
            "arena",
            "armory",
            "atm-page",
            "atm-screen",
            "characters",
            "chat",
            "coffee-shop",
            "compatible",
            "compound",
            "emotes",
            "garage",
            "garage-props",
            "gfx-hud",
            "hud-demo",
            "nui-demo",
            "pause-garage",
            "phone-apps",
            "phone-demo",
            "textures",
            "valet",
            "wardrobe",
            "world-clock"
        ],
        "a new example is started by this test too"
    );
    let database =
        std::env::temp_dir().join(format!("romevi-examples-{}.sqlite", std::process::id()));
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        root,
        database.clone(),
        names.clone(),
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert_eq!(host.running_names(), names);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    let warned: Vec<&String> = names
        .iter()
        .filter(|name| host.runtime.warnings(name) != 0)
        .collect();
    assert!(warned.is_empty(), "these start with a warning: {warned:?}");

    // A player joins, the timers run a while, and the player leaves.
    host.players(vec![player(1)]);
    host.in_world(1, true);
    for second in 1..=5 {
        host.runtime.tick(
            std::time::Duration::from_secs(second),
            std::time::Duration::from_millis(20),
        );
        host.outgoing();
    }
    host.players(Vec::new());
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    host.stop_all();
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    let _ = std::fs::remove_file(&database);
}

/// The chat example: a line goes to everyone, a refused command's answer to its player only, a
/// line too long or past the rate is refused with a notice, and the rate's window passes with
/// the server's clock.
#[test]
fn the_chat_example_sends_lines_answers_commands_and_keeps_its_limits() {
    use romevi_session::packet::{ToClient, ToServer};
    let database =
        std::env::temp_dir().join(format!("romevi-chat-example-{}.sqlite", std::process::id()));
    let mut host = Host::with_starts(examples(), database.clone(), vec!["chat".into()]).unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1), player(2)]);
    host.in_world(1, true);
    host.in_world(2, true);
    // What each player's page was sent since the last call: (action, text).
    let heard = |host: &mut Host, id: u64| -> Vec<(String, String)> {
        host.outgoing();
        romevi_session::packet::lines(&host.pull(id))
            .filter_map(|line| match ToClient::decode(line).unwrap() {
                ToClient::NuiMessage { resource, data } if resource == "chat" => Some((
                    data["action"].as_str().unwrap_or_default().to_owned(),
                    data["text"].as_str().unwrap_or_default().to_owned(),
                )),
                _ => None,
            })
            .collect()
    };
    let lines = |heard: &[(String, String)], action: &str| {
        heard.iter().filter(|(kind, _)| kind == action).count()
    };
    let mut call = 0;
    let mut send = |host: &mut Host, text: &str| {
        call += 1;
        let packet = ToServer::NuiCallback {
            resource: "chat".into(),
            name: "send".into(),
            id: call,
            body: serde_json::json!({ "text": text }),
        };
        host.push(1, &packet.encode().unwrap()).unwrap();
    };
    let tick = |host: &mut Host, seconds: u64| {
        host.runtime.tick(
            std::time::Duration::from_secs(seconds),
            std::time::Duration::from_millis(100),
        );
    };
    tick(&mut host, 1);
    heard(&mut host, 1);
    heard(&mut host, 2);
    // A line reaches everyone, with the spaces around it cut.
    send(&mut host, "  hello  ");
    assert!(heard(&mut host, 2).contains(&("line".into(), "hello".into())));
    assert!(heard(&mut host, 1).contains(&("line".into(), "hello".into())));
    // Too long: refused with a notice, and nobody else hears it.
    send(&mut host, &"x".repeat(300));
    assert_eq!(lines(&heard(&mut host, 1), "notice"), 1);
    assert_eq!(lines(&heard(&mut host, 2), "line"), 0);
    // Four more lines fill the five of the window; the sixth is refused.
    for n in 2..=6 {
        send(&mut host, &format!("line {n}"));
    }
    let first = heard(&mut host, 1);
    assert_eq!(lines(&first, "line"), 4, "{first:?}");
    assert_eq!(lines(&first, "notice"), 1, "{first:?}");
    // Once the window has passed on the server's clock, they may write again.
    tick(&mut host, 12);
    heard(&mut host, 2);
    send(&mut host, "later");
    assert!(heard(&mut host, 2).contains(&("line".into(), "later".into())));
    assert!(heard(&mut host, 1).contains(&("line".into(), "later".into())));
    // A command they may not run: the server's answer shows in their page only.
    send(&mut host, "/kick 2 no");
    let mut answered = Vec::new();
    for _ in 0..4 {
        tick(&mut host, 13);
        answered.extend(heard(&mut host, 1));
    }
    assert_eq!(lines(&answered, "line"), 1, "{answered:?}");
    assert_eq!(lines(&heard(&mut host, 2), "line"), 0);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    host.stop_all();
    let _ = std::fs::remove_file(&database);
}

/// The phone-apps example: its two apps and what it puts in Contacts and Messages reach a game that
/// shows them, a job is taken through the list as the game reports it, and the notes' page is
/// answered and counted on its tile.
#[test]
fn the_phone_example_lists_jobs_answers_its_page_and_hears_the_player() {
    use romevi_session::Order;
    use romevi_session::packet::{ToClient, ToServer};
    use romevi_session::phone::apps::{Act, Content, Done, View};
    use romevi_session::phone::{Event, Kind, Support, Target};
    let database = std::env::temp_dir().join(format!(
        "romevi-phone-example-{}.sqlite",
        std::process::id()
    ));
    let starts = vec!["phone-apps".into()];
    let mut host = Host::with_starts(examples(), database.clone(), starts).unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let say = |host: &mut Host, packet: ToServer| host.push(1, &packet.encode().unwrap()).unwrap();
    say(&mut host, ToServer::PhoneSupport(Support::ALL));
    say(&mut host, ToServer::PhoneAppsSupport { shows: true });
    host.runtime
        .fire("Player.OnSpawned", &[serde_json::json!(1)]);
    let told = |host: &mut Host| -> Vec<ToClient> {
        host.outgoing();
        let orders = std::mem::take(host.queues.get_mut(&1).unwrap());
        let mut packets: Vec<ToClient> = orders.into_iter().map(ToClient::Order).collect();
        loop {
            let answer = host.pull(1);
            if answer.is_empty() {
                return packets;
            }
            let lines = romevi_session::packet::lines(&answer);
            packets.extend(lines.map(|line| ToClient::decode(line).unwrap()));
        }
    };
    let first = told(&mut host);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    let setup = first.iter().rev().find_map(|packet| match packet {
        ToClient::Order(Order::Phone(setup)) => Some(setup.clone()),
        _ => None,
    });
    let setup = setup.expect("the phone's apps");
    let tile = |label: &str| {
        let found = setup.apps.iter().find(|app| app.label == label);
        found.unwrap_or_else(|| panic!("no {label}")).id
    };
    let shown = first.iter().rev().find_map(|packet| match packet {
        ToClient::PhoneApps { apps } => Some(apps.clone()),
        _ => None,
    });
    let shown = shown.expect("the apps that show their own");
    let content = |id: u32| &shown.iter().find(|shown| shown.app == id).unwrap().content;
    assert!(matches!(
        content(tile("Notes")),
        Content::Page { page, .. } if page == "ui/notes.html"
    ));
    for label in ["Jobs", "Contacts", "Messages"] {
        assert_eq!(content(tile(label)), &Content::List, "{label}");
    }

    let jobs = tile("Jobs");
    say(
        &mut host,
        ToServer::PhoneEvent(Event {
            kind: Kind::Opened,
            app: Target::App(jobs),
            row: 0,
            list: false,
            album: None,
        }),
    );
    let view = |host: &mut Host| -> View {
        let views = told(host).into_iter().rev();
        let mut views = views.filter_map(|packet| match packet {
            ToClient::PhoneView(view) => Some(view),
            _ => None,
        });
        views.next().expect("a view")
    };
    let labels =
        |view: &View| -> Vec<String> { view.rows.iter().map(|row| row.label.clone()).collect() };
    let list = view(&mut host);
    assert_eq!(list.title, "Jobs near you");
    assert_eq!(labels(&list), ["Delivery", "Tow truck"], "the first tab's");
    let act = |view: &View, act: Act| {
        ToServer::PhoneAct(Done {
            app: jobs,
            serial: view.serial,
            act,
        })
    };
    say(&mut host, act(&list, Act::Row(list.rows[0].key)));
    let open = view(&mut host);
    let offered = open.rows.iter().find(|row| row.label == "Take this job");
    say(&mut host, act(&open, Act::Row(offered.unwrap().key)));
    let after = view(&mut host);
    assert!(
        !labels(&after).contains(&"Take this job".to_owned()),
        "a job that is taken is not offered again"
    );

    say(
        &mut host,
        ToServer::NuiCallback {
            resource: "phone-apps".into(),
            name: "add".into(),
            id: 1,
            body: serde_json::json!({ "text": "Buy water" }),
        },
    );
    let badge = told(&mut host).into_iter().rev().find_map(|packet| {
        let ToClient::Order(Order::Phone(setup)) = packet else {
            return None;
        };
        setup.apps.into_iter().find(|app| app.label == "Notes (1)")
    });
    assert!(badge.is_some_and(|app| app.badge), "the note is counted");
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    host.stop_all();
    let _ = std::fs::remove_file(&database);
}

/// What the examples are written in: the scripting API's words, none of the old ones.
#[test]
fn the_examples_are_written_in_the_scripting_api() {
    let root = examples().join("[examples]");
    let old_lua = [
        "server_script",
        "shared_script",
        "fx_version",
        "AddEventHandler",
        "RegisterCommand",
        "RegisterNetEvent",
        "TriggerClientEvent",
        "TriggerEvent",
        "CreateThread",
        "SetTimeout",
        "Citizen",
        "GetPlayerName",
        "InvokeNative",
        "SendNUIMessage",
        "RegisterNUICallback",
        "SetNuiFocus",
        "GetResourceKvp",
        "SetResourceKvp",
        "CancelEvent",
        "vector3(",
        "json.",
    ];
    let old_page = [
        "GetParentResourceName",
        "fetch(",
        "addEventListener('message'",
    ];
    for path in files(&root) {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let shown = path.display();
        let words: &[&str] = match path.extension().and_then(|e| e.to_str()) {
            Some("lua") => &old_lua,
            Some("js") | Some("html") => &old_page,
            _ => &[],
        };
        for word in words {
            assert!(!text.contains(word), "{shown} uses `{word}`");
        }
        if path.file_name().is_some_and(|name| name == "manifest.toml") {
            assert!(text.contains("scripts = ["), "{shown} lists no `scripts`");
        }
    }
}

/// A resources folder with the chat example and resources that hold its lines back, two
/// players in it, and what they hear.
struct ChatRoom {
    fixture: super::tests::Fixture,
    host: Host,
    /// The last id of a page's call.
    call: u64,
}

/// A resource whose checks register as the guide says: when it or the chat starts.
const FILTER: &str = "
local function words(player, text)
    if text:find('bad', 1, true) then return false, 'that word is not allowed' end
    if text == 'quiet' then return false end
    if text == 'long' then return false, string.rep('r', 300) end
    print('checked ' .. text)
end
local function broken(player, text)
    if text == 'boom' then error('broken check') end
end
local function waits(player, text)
    if text == 'wait' then Thread.Wait(10) end
end
local function register()
    local chat = Resource.Import('chat')
    chat.Check('words', words)
    chat.Check('broken', broken)
    chat.Check('waits', waits)
end
Resource.OnStarted(function(name)
    if name == Resource.Name or name == 'chat' then register() end
end)
";

/// A resource that registers its check at the top level of its script.
const AT_THE_TOP: &str = "
Resource.Import('chat').Check('words', function(player, text)
    if text:find('bad', 1, true) or text == 'nope' then return false, 'no' end
end)
";

/// A resource that gives the chat more checks than it keeps, and replaces one by its name.
const MANY: &str = "
local chat = Resource.Import('chat')
for n = 1, 8 do chat.Check('c' .. n, function() end) end
local ok, why = pcall(chat.Check, 'c9', function() end)
print('ninth ' .. tostring(ok) .. ' ' .. tostring(why))
chat.Check('c1', function(player, text) if text == 'stop' then return false, 'replaced' end end)
";

/// The manifest of a resource that needs the chat.
const NEEDS_CHAT: &str = "dependencies = ['chat']\nscripts = ['server.lua']";

impl ChatRoom {
    /// The chat and `others` (name, script), all started, with players 1 and 2 in the world.
    fn new(others: &[(&str, &str)]) -> Self {
        let fixture = super::tests::Fixture::new();
        let chat = examples().join("[examples]").join("chat");
        for file in files(&chat) {
            let copy = fixture
                .0
                .join("chat")
                .join(file.strip_prefix(&chat).unwrap());
            std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
            std::fs::copy(&file, copy).unwrap();
        }
        let mut starts = vec!["chat"];
        for (name, script) in others {
            fixture.resource(name, NEEDS_CHAT, script);
            starts.push(name);
        }
        let mut host = fixture.host(&starts);
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host.players(vec![player(1), player(2)]);
        host.in_world(1, true);
        host.in_world(2, true);
        let mut room = Self {
            fixture,
            host,
            call: 0,
        };
        room.tick(1);
        room.heard(1);
        room.heard(2);
        room
    }

    fn tick(&mut self, seconds: u64) {
        self.host.runtime.tick(
            std::time::Duration::from_secs(seconds),
            std::time::Duration::from_millis(100),
        );
    }

    /// Player 1 sends `text` from the chat's line.
    fn send(&mut self, text: &str) {
        self.call += 1;
        let packet = romevi_session::packet::ToServer::NuiCallback {
            resource: "chat".into(),
            name: "send".into(),
            id: self.call,
            body: serde_json::json!({ "text": text }),
        };
        self.host.push(1, &packet.encode().unwrap()).unwrap();
    }

    /// What player `id`'s chat page was sent since the last call, of `action`: the texts.
    fn heard_of(&mut self, id: u64, action: &str) -> Vec<String> {
        self.heard(id)
            .into_iter()
            .filter(|(kind, _)| kind == action)
            .map(|(_, text)| text)
            .collect()
    }

    /// What player `id`'s chat page was sent since the last call: (action, text).
    fn heard(&mut self, id: u64) -> Vec<(String, String)> {
        use romevi_session::packet::ToClient;
        self.host.outgoing();
        romevi_session::packet::lines(&self.host.pull(id))
            .filter_map(|line| match ToClient::decode(line).unwrap() {
                ToClient::NuiMessage { resource, data } if resource == "chat" => Some((
                    data["action"].as_str().unwrap_or_default().to_owned(),
                    data["text"].as_str().unwrap_or_default().to_owned(),
                )),
                _ => None,
            })
            .collect()
    }

    /// Player 1 sends `text`: the lines player 2 heard, and the notices player 1 got.
    fn exchange(&mut self, text: &str) -> (Vec<String>, Vec<String>) {
        self.send(text);
        let notices = self.heard_of(1, "notice");
        (self.heard_of(2, "line"), notices)
    }

    /// What the resources printed that contains `part`.
    fn printed(&self, part: &str) -> Vec<String> {
        let printed = self.host.printed.iter().map(|(_, message)| message);
        printed
            .filter(|message| message.contains(part))
            .cloned()
            .collect()
    }

    fn finish(mut self) {
        assert!(
            self.host.runtime.errors.is_empty(),
            "{:#?}",
            self.host.runtime.errors
        );
        self.host.stop_all();
        drop(self.host);
        drop(self.fixture);
    }
}

/// A check holds a line back: nobody hears it and its player is told why, once (a long reason
/// cut); a check that gives no reason holds it back without a word.
#[test]
fn a_chat_check_holds_a_line_back_with_or_without_a_reason() {
    let mut room = ChatRoom::new(&[("filter", FILTER)]);
    let (lines, notices) = room.exchange("a bad line");
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(notices, ["Not sent: that word is not allowed"]);
    let (lines, notices) = room.exchange("quiet");
    assert!(
        lines.is_empty() && notices.is_empty(),
        "{lines:?} {notices:?}"
    );
    let (_, notices) = room.exchange("long");
    assert_eq!(notices, [format!("Not sent: {}", "r".repeat(200))]);
    let (lines, notices) = room.exchange("fine");
    assert_eq!(lines, ["fine"]);
    assert!(notices.is_empty(), "{notices:?}");
    room.finish();
}

/// A check that fails, or tries to wait, lets the line pass and is reported once.
#[test]
fn a_failing_chat_check_lets_lines_pass_and_is_reported_once() {
    let mut room = ChatRoom::new(&[("filter", FILTER)]);
    for text in ["boom", "boom", "wait", "wait"] {
        let (lines, _) = room.exchange(text);
        assert_eq!(lines, [text]);
    }
    let reported = room.printed("check 'broken' failed");
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0].contains("broken check"), "{reported:?}");
    let waited = room.printed("check 'waits' failed");
    assert_eq!(waited.len(), 1, "{waited:?}");
    assert!(waited[0].contains("Thread.Wait"), "{waited:?}");
    room.finish();
}

/// A resource keeps eight checks; a ninth is refused, and one given again by its name replaces
/// the first.
#[test]
fn the_chat_keeps_eight_checks_a_resource_and_replaces_one_by_name() {
    let mut room = ChatRoom::new(&[("many", MANY)]);
    let ninth = room.printed("ninth");
    assert_eq!(ninth.len(), 1, "{ninth:?}");
    assert!(ninth[0].starts_with("ninth false"), "{ninth:?}");
    assert!(ninth[0].contains("at most 8 checks"), "{ninth:?}");
    let (lines, notices) = room.exchange("stop");
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(notices, ["Not sent: replaced"]);
    room.finish();
}

/// Once the resource that holds lines back stops, its checks go with it: lines pass, and
/// nothing fails.
#[test]
fn a_stopped_resource_holds_no_chat_line_back() {
    let mut room = ChatRoom::new(&[("filter", FILTER)]);
    room.host.console("stop filter").unwrap();
    let (lines, notices) = room.exchange("a bad line");
    assert_eq!(lines, ["a bad line"]);
    assert!(notices.is_empty(), "{notices:?}");
    assert!(room.printed("failed").is_empty());
    room.finish();
}

/// A line past the rate limit is refused before any check sees it.
#[test]
fn a_rate_limited_chat_line_reaches_no_check() {
    let mut room = ChatRoom::new(&[("filter", FILTER)]);
    for n in 1..=6 {
        room.send(&format!("line {n}"));
    }
    assert_eq!(room.heard_of(2, "line").len(), 5);
    assert_eq!(
        room.printed("checked").len(),
        5,
        "{:?}",
        room.printed("checked")
    );
    room.finish();
}

/// A resource restarted stops before it starts again: the chat drops its old checks first, so
/// the ones its new copy gives at the top of its script stay, now after the other resources'.
#[test]
fn a_restarted_resource_keeps_the_chat_checks_it_gives_again() {
    let mut room = ChatRoom::new(&[("top", AT_THE_TOP), ("filter", FILTER)]);
    let (_, notices) = room.exchange("a bad line");
    assert_eq!(notices, ["Not sent: no"], "the check given first holds it");
    room.host.console("restart top").unwrap();
    let (lines, notices) = room.exchange("a bad line");
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(notices, ["Not sent: that word is not allowed"]);
    let (lines, notices) = room.exchange("nope");
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(notices, ["Not sent: no"], "the new copy's check");
    room.host.console("restart filter").unwrap();
    let (lines, notices) = room.exchange("quiet");
    assert!(
        lines.is_empty() && notices.is_empty(),
        "{lines:?} {notices:?}"
    );
    room.finish();
}

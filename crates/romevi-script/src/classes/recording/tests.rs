// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{Outbound, Runtime};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

const MANIFEST: &[u8] =
    b"scripts = ['main.lua']\npermissions = { microphone = 'A voicemail', screen = 'A replay' }";

fn started(script: &str) -> Runtime {
    started_with(MANIFEST, script)
}

fn started_with(manifest: &[u8], script: &str) -> Runtime {
    let files = BTreeMap::from([
        ("manifest.toml".to_owned(), manifest.to_vec()),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    let bundle = CachedResource {
        info: ResourceInfo {
            name: "voicemail".into(),
            version_hash: version_hash(&files),
        },
        files,
    };
    let mut runtime = Runtime::new();
    runtime.start(&bundle).unwrap();
    runtime.set_players(&[crate::ScriptPlayer {
        id: 3,
        name: "p3".into(),
        identifier: None,
        coords: None,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }]);
    runtime
}

const SCRIPT: &str = r#"
    local current
    Recording.OnEnded(function(recording, reason, file)
        print(('ended %s %s %s %s'):format(recording.Name, reason, file.name, tostring(recording.Active)))
    end)
    Command.Register('go', function()
        local ok, recording = pcall(function()
            return Player.Get(3):RecordVoice({ name = 'hello' }):Await()
        end)
        if not ok then return print('no: ' .. tostring(recording)) end
        current = recording
        print(('started %s %s %s'):format(recording.Name, recording.Kind, tostring(recording.Active)))
        local file = recording:Stop():Await()
        print('stopped ' .. file.name .. ' ' .. file.bytes)
    end)
"#;

/// The recordings asked (id, name) and stopped (id), and what the scripts printed.
fn drained(runtime: &mut Runtime) -> (Vec<(u64, String)>, Vec<u64>, Vec<String>) {
    let (mut asked, mut stopped, mut printed) = (Vec::new(), Vec::new(), Vec::new());
    for out in runtime.drain() {
        match out {
            Outbound::Record {
                id, name, player, ..
            } => {
                assert_eq!(player, 3);
                asked.push((id, name));
            }
            Outbound::RecordStop { id, .. } => stopped.push(id),
            Outbound::Log { message, .. } => printed.push(message),
            _ => {}
        }
    }
    (asked, stopped, printed)
}

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(5));
}

#[test]
fn a_recording_starts_stops_and_ends_with_its_file() {
    let mut runtime = started(SCRIPT);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, _) = drained(&mut runtime);
    let (id, name) = asked[0].clone();
    assert_eq!(name, "hello");
    runtime.fire(
        "romevi:recordStarted",
        &[json!(id), json!("hello.ogg"), json!(true)],
    );
    tick(&mut runtime, 10);
    let (_, stopped, printed) = drained(&mut runtime);
    assert_eq!(printed, ["started hello.ogg voice true"]);
    assert_eq!(stopped, [id]);
    let file = json!({ "name": "hello.ogg", "kind": "voice", "bytes": 120, "seconds": 2.0 });
    runtime.fire(
        "romevi:recordEnded",
        &[json!(id), json!("stopped"), file.clone()],
    );
    runtime.fire("Recording.OnEnded", &[json!(id), json!("stopped"), file]);
    tick(&mut runtime, 20);
    let (_, _, printed) = drained(&mut runtime);
    assert!(
        printed.contains(&"stopped hello.ogg 120".to_owned()),
        "{printed:?}"
    );
    assert!(
        printed.contains(&"ended hello.ogg stopped hello.ogg false".to_owned()),
        "{printed:?}"
    );
}

#[test]
fn a_refusal_rejects_and_another_resources_recording_is_not_heard() {
    let mut runtime = started(SCRIPT);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, _) = drained(&mut runtime);
    let id = asked[0].0;
    runtime.fire("romevi:recordStarted", &[json!(id + 1000), json!("x.ogg")]);
    runtime.fire(
        "romevi:recordRefused",
        &[json!(id), json!("the player did not allow it")],
    );
    tick(&mut runtime, 10);
    assert_eq!(drained(&mut runtime).2, ["no: the player did not allow it"]);
}

#[test]
fn unknown_options_and_an_unnamed_permission_are_errors_of_the_script() {
    let script = "Command.Register('go', function()
        print(pcall(function() Player.Get(3):RecordVoice({ title = 'x' }) end))
    end)";
    let mut runtime = started(script);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, printed) = drained(&mut runtime);
    assert!(
        asked.is_empty() && printed[0].contains("title"),
        "{printed:?}"
    );
    let mut runtime = started_with(b"scripts = ['main.lua']", script);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, printed) = drained(&mut runtime);
    let why = "voicemail does not name `microphone` in its manifest's `permissions`";
    assert!(asked.is_empty() && printed[0].contains(why), "{printed:?}");
}

#[test]
fn a_screen_recording_asks_with_its_picture_and_checks_its_numbers() {
    let script = "Command.Register('go', function()
            Player.Get(3):RecordScreen({ name = 'race', width = 1280, fps = 30 })
            Player.Get(3):RecordVoice()
            Player.Get(3):RecordScreen({ name = 'still', sound = false })
            print(pcall(function() Player.Get(3):RecordScreen({ fps = 60 }) end))
            print(pcall(function() Player.Get(3):RecordVoice({ fps = 30 }) end))
        end)";
    let mut runtime = started(script);
    runtime.command(0, "go", true).unwrap();
    let mut videos = Vec::new();
    let mut printed = Vec::new();
    for out in runtime.drain() {
        match out {
            Outbound::Record {
                video, name, sound, ..
            } => videos.push((name, video, sound)),
            Outbound::Log { message, .. } => printed.push(message),
            _ => {}
        }
    }
    let picture = romevi_session::screen::Video {
        width: 1280,
        fps: 30,
        kbps: romevi_session::screen::DEFAULT_BITRATE,
    };
    assert_eq!(
        videos,
        [
            ("race".to_owned(), Some(picture), true),
            (String::new(), None, false),
            ("still".to_owned(), Some(Default::default()), false),
        ]
    );
    assert!(printed[0].contains("fps is 5 to 30"), "{printed:?}");
    assert!(printed[1].contains("fps"), "{printed:?}");
}

#[test]
fn a_screen_recording_says_whether_it_got_sound() {
    let script = "Command.Register('go', function()
            local first = Player.Get(3):RecordScreen():Await()
            print(first.Kind, first.Sound)
            local second = Player.Get(3):RecordScreen():Await()
            print(second.Kind, second.SilentReason, second.Sound)
        end)";
    let mut runtime = started(script);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, _) = drained(&mut runtime);
    let first = [json!(asked[0].0), json!("a.mp4"), json!(true)];
    runtime.fire("romevi:recordStarted", &first);
    tick(&mut runtime, 10);
    let (asked, _, printed) = drained(&mut runtime);
    assert!(printed[0].ends_with("true"), "{printed:?}");
    let second = [
        json!(asked[0].0),
        json!("b.mp4"),
        json!(false),
        json!("no encoder"),
    ];
    runtime.fire("romevi:recordStarted", &second);
    tick(&mut runtime, 20);
    let (_, _, printed) = drained(&mut runtime);
    assert!(printed[0].contains("no encoder"), "{printed:?}");
    assert!(printed[0].ends_with("false"), "{printed:?}");
}

#[test]
fn the_codec_is_what_the_file_says() {
    let script = r#"
        Command.Register('screen', function()
            local screen = Player.Get(3):RecordScreen():Await()
            print('before ' .. tostring(screen:GetCodec()))
            local file = screen:Stop():Await()
            print('after ' .. tostring(screen:GetCodec()) .. ' ' .. tostring(file.codec))
        end)
    "#;
    let mut runtime = started(script);
    runtime.command(0, "screen", true).unwrap();
    let (asked, _, _) = drained(&mut runtime);
    let screen = asked[0].0;
    runtime.fire("romevi:recordStarted", &[json!(screen), json!("s.mp4")]);
    tick(&mut runtime, 10);
    let (_, _, printed) = drained(&mut runtime);
    assert!(printed.contains(&"before nil".to_owned()), "{printed:?}");
    let file =
        json!({ "name": "s.mp4", "kind": "screen", "bytes": 9, "seconds": 1.0, "codec": "mjpeg" });
    runtime.fire(
        "romevi:recordEnded",
        &[json!(screen), json!("stopped"), file],
    );
    tick(&mut runtime, 10);
    let (_, _, printed) = drained(&mut runtime);
    assert_eq!(printed, ["after mjpeg mjpeg"]);
}

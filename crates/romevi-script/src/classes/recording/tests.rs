// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{Outbound, Runtime};
use romevi_session::resource::{ResourceInfo, cache::CachedResource, cache::version_hash};
use serde_json::json;
use std::{collections::BTreeMap, time::Duration};

fn started(script: &str) -> Runtime {
    let files = BTreeMap::from([
        ("manifest.lua".to_owned(), b"script 'main.lua'".to_vec()),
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
            return Player.Get(3):RecordVoice({ name = 'hello', reason = 'a message' }):Await()
        end)
        if not ok then return print('no: ' .. tostring(recording)) end
        current = recording
        print(('started %s %s %s'):format(recording.Name, recording.Kind, tostring(recording.Active)))
        local file = recording:Stop():Await()
        print('stopped ' .. file.name .. ' ' .. file.bytes)
    end)
"#;

/// The recordings asked (id, name, reason) and stopped (id), and what the scripts printed.
#[allow(clippy::type_complexity)]
fn drained(runtime: &mut Runtime) -> (Vec<(u64, String, String)>, Vec<u64>, Vec<String>) {
    let (mut asked, mut stopped, mut printed) = (Vec::new(), Vec::new(), Vec::new());
    for out in runtime.drain() {
        match out {
            Outbound::Record {
                id,
                name,
                reason,
                player,
                ..
            } => {
                assert_eq!(player, 3);
                asked.push((id, name, reason));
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
    let (id, name, reason) = asked[0].clone();
    assert_eq!((name.as_str(), reason.as_str()), ("hello", "a message"));
    runtime.fire("romevi:recordStarted", &[json!(id), json!("hello.ogg")]);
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
fn unknown_options_and_a_long_reason_are_errors_of_the_script() {
    let script = format!(
        "Command.Register('go', function()
            print(pcall(function() Player.Get(3):RecordVoice({{ title = 'x' }}) end))
            print(pcall(function() Player.Get(3):RecordVoice({{ reason = '{}' }}) end))
        end)",
        "a".repeat(romevi_session::capture::MAX_REASON + 1)
    );
    let mut runtime = started(&script);
    runtime.command(0, "go", true).unwrap();
    let (asked, _, printed) = drained(&mut runtime);
    assert!(asked.is_empty());
    assert!(printed[0].contains("title"), "{printed:?}");
    assert!(printed[1].contains("reason is at most"), "{printed:?}");
}

#[test]
fn a_screen_recording_asks_with_its_picture_and_checks_its_numbers() {
    let script = "Command.Register('go', function()
            Player.Get(3):RecordScreen({ name = 'race', width = 1280, fps = 30 })
            Player.Get(3):RecordVoice()
            print(pcall(function() Player.Get(3):RecordScreen({ fps = 60 }) end))
            print(pcall(function() Player.Get(3):RecordVoice({ fps = 30 }) end))
        end)";
    let mut runtime = started(script);
    runtime.command(0, "go", true).unwrap();
    let mut videos = Vec::new();
    let mut printed = Vec::new();
    for out in runtime.drain() {
        match out {
            Outbound::Record { video, name, .. } => videos.push((name, video)),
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
        [("race".to_owned(), Some(picture)), (String::new(), None)]
    );
    assert!(printed[0].contains("fps is 5 to 30"), "{printed:?}");
    assert!(printed[1].contains("fps"), "{printed:?}");
}

#[test]
fn the_codec_is_opus_for_the_voice_and_the_files_for_the_screen() {
    let script = r#"
        Command.Register('go', function()
            local voice = Player.Get(3):RecordVoice():Await()
            print('voice ' .. tostring(voice:GetCodec()))
        end)
        Command.Register('screen', function()
            local screen = Player.Get(3):RecordScreen():Await()
            print('before ' .. tostring(screen:GetCodec()))
            local file = screen:Stop():Await()
            print('after ' .. tostring(screen:GetCodec()) .. ' ' .. tostring(file.codec))
        end)
    "#;
    let mut runtime = started(script);
    runtime.command(0, "go", true).unwrap();
    runtime.command(0, "screen", true).unwrap();
    let (asked, _, _) = drained(&mut runtime);
    let (voice, screen) = (asked[0].0, asked[1].0);
    runtime.fire("romevi:recordStarted", &[json!(voice), json!("v.ogg")]);
    runtime.fire("romevi:recordStarted", &[json!(screen), json!("s.mp4")]);
    tick(&mut runtime, 10);
    let (_, _, printed) = drained(&mut runtime);
    assert!(printed.contains(&"voice opus".to_owned()), "{printed:?}");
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

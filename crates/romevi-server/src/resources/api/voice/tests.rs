// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Voice` from scripts: ranges, players' ranges, transmitting, channels and who hears whom,
//! kept by the server's voice relay.
use crate::resources::host::Host;
use crate::resources::tests::{Fixture, SEEN, player, seen};
use crate::world::voice::Membership;
use serde_json::{Value, json};

mod effects;

const RADIO: &str = r#"
    local function r(ok, why) if ok == nil then return 'nil' end return ok and 'ok' or why end
    Command.Register('off', function()
        seen('off', Voice.IsEnabled(), Voice.GetDefaultRange(), r(Voice.SetRange('whisper', 2)))
    end)
    Command.Register('ranges', function()
        local p = Player.Get(1)
        seen('ranges', r(Voice.SetRange('whisper', 2)), r(Voice.SetRange('shout', 60)),
            r(Voice.SetPlayerRange(p, 'shout')), r(Voice.SetPlayerRange(p, 'sing')),
            Voice.GetPlayerRange(p), Voice.GetRange('shout'), Voice.GetRanges(),
            Voice.GetDefaultRange(), Voice.RemoveRange('shout'), Voice.GetPlayerRange(p))
    end)
    Command.Register('channels', function()
        local p, q = Player.Get(1), Player.Get(2)
        seen('channels', r(Voice.JoinChannel(p, 'police')), r(Voice.JoinChannel(q, 'police', 'radio')),
            r(Voice.SetTransmitting(q, true)), Voice.IsTransmitting(q), Voice.GetPlayerChannels(q))
        local ids = {}
        for _, player in ipairs(Voice.GetChannelPlayers('police')) do ids[#ids + 1] = player.Id end
        seen('members', ids, Voice.LeaveChannel(p, 'police'), Voice.LeaveChannel(p, 'police'))
    end)
    Command.Register('bad', function()
        seen('bad', (pcall(Voice.SetRange, '', 2)), (pcall(Voice.SetRange, 'far', 1001)),
            (pcall(Voice.JoinChannel, Player.Get(1), 'x', 'shout')),
            (pcall(Voice.JoinChannel, Player.Get(1), string.rep('x', 65))),
            r(Voice.SetPlayerRange(9, 'whisper')))
    end)
    Command.Register('hearing', function()
        local p, q = Player.Get(1), Player.Get(2)
        seen('hearing', r(Voice.SetMuted(p, q, true)), Voice.IsMuted(p, q), Voice.IsMuted(q, p),
            r(Voice.SetVolume(q, p, 40)), Voice.GetVolume(q, p), Voice.GetVolume(p, q),
            r(Voice.SetMuted(p, p, true)), (pcall(Voice.SetVolume, p, q, 201)),
            r(Voice.SetMuted(p, 9, true)))
    end)
"#;

fn run(host: &mut Host, line: &str) -> Vec<Vec<Value>> {
    host.console(line).unwrap();
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing();
    seen(host)
}

/// What the reference's example of `Voice.IsEnabled` does: a script asks in its first line.
#[test]
fn a_script_s_first_line_finds_voice_on() {
    let fixture = Fixture::new();
    fixture.resource(
        "radio",
        "scripts = ['server.lua']",
        &format!("{SEEN} seen(Voice.IsEnabled(), Voice.GetDefaultRange())"),
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_voice(30.0).unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["radio".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.outgoing();
    assert_eq!(seen(&mut host), [vec![json!(true), json!(30.0)]]);
}

#[test]
fn scripts_set_ranges_and_channels_on_the_servers_voice() {
    let fixture = Fixture::new();
    fixture.resource(
        "radio",
        "scripts = ['server.lua']",
        &format!("{SEEN}\n{RADIO}"),
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["radio".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1), player(2)]);
    // No voice on the server: nothing is kept.
    assert_eq!(
        run(&mut host, "off"),
        [vec![
            json!("off"),
            json!(false),
            Value::Null,
            json!("unsupported")
        ]]
    );
    server.set_voice(30.0).unwrap();
    assert_eq!(
        run(&mut host, "ranges"),
        [vec![
            json!("ranges"),
            json!("ok"),
            json!("ok"),
            json!("ok"),
            json!("invalid"),
            json!("shout"),
            json!(60.0),
            json!({ "whisper": 2.0, "shout": 60.0 }),
            json!(30.0),
            json!(true),
            Value::Null,
        ]]
    );
    assert_eq!(
        run(&mut host, "channels"),
        [
            vec![
                json!("channels"),
                json!("ok"),
                json!("ok"),
                json!("ok"),
                json!(true),
                json!({ "police": "radio" }),
            ],
            vec![json!("members"), json!([1, 2]), json!(true), json!(false)],
        ]
    );
    assert_eq!(
        run(&mut host, "bad"),
        [vec![
            json!("bad"),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
            json!("gone"),
        ]]
    );
    assert_eq!(
        run(&mut host, "hearing"),
        [vec![
            json!("hearing"),
            json!("ok"),
            json!(true),
            json!(false),
            json!("ok"),
            json!(40),
            json!(100),
            json!("invalid"),
            json!(false),
            json!("gone"),
        ]]
    );
    // The relay keeps what was set; a player who leaves takes theirs with them.
    let kept = |id| {
        server
            .shared
            .voice_talk(|talk| {
                (
                    talk.player_channels(id).get("police").copied(),
                    talk.transmitting(id),
                    talk.muted(1, id),
                )
            })
            .unwrap()
    };
    assert_eq!(kept(2), (Some(Membership::Radio), true, true));
    host.players(vec![player(1)]);
    assert_eq!(kept(2), (None, false, false));
    host.stop_all();
}

const TALKING: &str = r#"
    local function r(ok, why) if ok == nil then return 'nil' end return ok and 'ok' or why end
    Voice.OnTalkingChanged(function(player, talking) seen('changed', player.Id, talking) end)
    Command.Register('quiet', function()
        seen('quiet', Voice.IsTalking(1), #Voice.GetTalking(), r(Voice.SetChannelVolume(1, 'police', 30)),
            Voice.GetChannelVolume(1, 'police'))
    end)
    Command.Register('talking', function()
        local ids = {}
        for _, player in ipairs(Voice.GetTalking()) do ids[#ids + 1] = player.Id end
        Voice.JoinChannel(1, 'police')
        Voice.JoinChannel(1, 'taxi', 'radio')
        seen('talking', Voice.IsTalking(1), Voice.IsTalking(2), ids, Voice.GetHeardChannels(1))
    end)
    Command.Register('volumes', function()
        seen('volumes', r(Voice.SetChannelVolume(2, 'police', 30)), r(Voice.SetChannelVolume(2, 'taxi', 200)),
            r(Voice.SetChannelVolume(2, 'taxi', 100)), Voice.GetChannelVolume(2, 'police'),
            Voice.GetChannelVolume(2, 'taxi'), Voice.GetChannelVolumes(2),
            (pcall(Voice.SetChannelVolume, 2, 'police', 201)), r(Voice.SetChannelVolume(9, 'police', 50)))
    end)
"#;

#[test]
fn scripts_read_who_is_talking_and_set_a_volume_per_channel() {
    let fixture = Fixture::new();
    fixture.resource(
        "talk",
        "scripts = ['server.lua']",
        &format!("{SEEN}\n{TALKING}"),
    );
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["talk".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1), player(2)]);
    assert_eq!(
        run(&mut host, "quiet"),
        [vec![
            json!("quiet"),
            json!(false),
            json!(0),
            json!("unsupported"),
            json!(100)
        ]]
    );
    server.set_voice(30.0).unwrap();
    let now = std::time::Instant::now();
    let talk = |change: &dyn Fn(&mut crate::world::voice::Talk) -> bool| {
        server.shared.voice_talk(|talk| change(talk)).unwrap()
    };
    assert!(talk(&|talk| talk.heard(1, now)));
    assert_eq!(
        run(&mut host, "talking"),
        [vec![
            json!("talking"),
            json!(true),
            json!(false),
            json!([1]),
            json!(["police"]),
        ]]
    );
    assert_eq!(
        run(&mut host, "volumes"),
        [vec![
            json!("volumes"),
            json!("ok"),
            json!("ok"),
            json!("ok"),
            json!(30),
            json!(100),
            json!({ "police": 30 }),
            json!(false),
            json!("gone"),
        ]]
    );
    // The stop: once the clock is past the hang, the hook hears it.
    assert!(server.shared.voice_quiet(now).is_empty());
    let quiet = server
        .shared
        .voice_quiet(now + crate::world::voice::TALKING_HANG);
    assert_eq!(quiet.len(), 1);
    for (_, event) in &quiet {
        super::hooks(&mut host.runtime, event);
    }
    host.outgoing();
    assert_eq!(
        seen(&mut host),
        [vec![json!("changed"), json!(1), json!(false)]]
    );
    assert!(!talk(&|talk| talk.is_talking(1)));
    host.stop_all();
}

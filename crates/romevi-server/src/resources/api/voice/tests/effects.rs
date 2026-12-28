// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Voice`'s effects from scripts: definitions with their bounds, where each applies, and which
//! one a listener hears.
use super::*;
use romevi_session::voice_effect::VoiceEffect;

const EFFECTS: &str = r#"
    local function r(ok, why) if ok == nil then return 'nil' end return ok and 'ok' or why end
    Command.Register('off', function()
        seen('off', r(Voice.SetEffect('radio', {})), Voice.RemoveEffect('radio'), Voice.GetEffect('radio'),
            r(Voice.SetChannelEffect('police', 'radio')), r(Voice.SetPlayerEffect(1, 'radio')),
            r(Voice.SetListenerEffect(1, 'radio')), r(Voice.SetPairEffect(1, 2, false)),
            Voice.GetHeardEffect(1, 2))
    end)
    Command.Register('define', function()
        seen('define', r(Voice.SetEffect('radio', { highpass = 350, lowpass = 3000.0, fade = 0.504 })),
            Voice.GetEffect('radio'), r(Voice.SetEffect('radio', { room = 70 })), Voice.GetEffects(),
            Voice.RemoveEffect('radio'), Voice.RemoveEffect('radio'), Voice.GetEffect('radio'))
    end)
    Command.Register('bad', function()
        local function refused(...) return not pcall(Voice.SetEffect, ...) end
        seen('bad', refused('', {}), refused('two words', {}), refused('x'), refused('x', 'loud'),
            refused('x', { wobble = 1 }), refused('x', { drive = 1.5 }), refused('x', { drive = '5' }),
            refused('x', { fade = 0 / 0 }), refused('x', { highpass = 300, lowpass = 300 }),
            not pcall(Voice.SetListenerEffect, 1, nil, 'far'), not pcall(Voice.SetPairEffect, 1, 2, true),
            next(Voice.GetEffects()) == nil)
    end)
    Command.Register('assign', function()
        for _, effect in ipairs({ 'radio', 'mask', 'dull', 'other' }) do Voice.SetEffect(effect, {}) end
        seen('assign', r(Voice.SetChannelEffect('police', 'radio')), Voice.GetChannelEffect('police'),
            r(Voice.SetPlayerEffect(2, 'mask')), Voice.GetPlayerEffect(2),
            Voice.GetHeardEffect(1, 2), Voice.GetHeardEffect(1, 2, 'police'), Voice.GetHeardEffect(1, 2, 'taxi'))
        seen('ears', r(Voice.SetListenerEffect(1, 'dull')), { Voice.GetListenerEffect(1) },
            Voice.GetHeardEffect(1, 2), Voice.GetHeardEffect(1, 2, 'police'),
            r(Voice.SetListenerEffect(1, 'dull', 'all')), { Voice.GetListenerEffect(1) },
            Voice.GetHeardEffect(1, 2, 'police'))
        seen('pair', Voice.GetPairEffect(1, 2), r(Voice.SetPairEffect(1, 2, false)), Voice.GetPairEffect(1, 2),
            Voice.GetHeardEffect(1, 2), r(Voice.SetPairEffect(1, 2, 'other')), Voice.GetHeardEffect(1, 2),
            r(Voice.SetPairEffect(1, 2, nil)), Voice.GetHeardEffect(1, 2))
        seen('clear', r(Voice.SetChannelEffect('police')), Voice.GetChannelEffect('police'),
            r(Voice.SetListenerEffect(1)), Voice.GetListenerEffect(1), Voice.GetHeardEffect(1, 2))
        seen('unknown', r(Voice.SetChannelEffect('police', 'none')), r(Voice.SetPlayerEffect(1, 'none')),
            r(Voice.SetListenerEffect(1, 'none')), r(Voice.SetPairEffect(1, 2, 'none')),
            r(Voice.SetPairEffect(1, 1, false)), r(Voice.SetPlayerEffect(9, 'mask')),
            r(Voice.SetListenerEffect(9, 'mask')), r(Voice.SetPairEffect(1, 9, 'mask')))
    end)
    Command.Register('try', function(_, args)
        local ok = pcall(Voice.SetEffect, 'try', { [args[1]] = tonumber(args[2]) })
        seen('try', ok)
    end)
    Command.Register('full', function()
        local made = 0
        while pcall(Voice.SetEffect, 'e' .. made, {}) do made = made + 1 end
        seen('full', made, r(Voice.SetEffect('e0', { drive = 1 })))
    end)
"#;

/// A host with the script above and players 1 and 2, on a server whose voice is still off.
fn host() -> (Fixture, crate::Server, Host) {
    let fixture = Fixture::new();
    fixture.resource(
        "fx",
        "scripts = ['server.lua']",
        &format!("{SEEN}\n{EFFECTS}"),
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
        vec!["fx".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1), player(2)]);
    (fixture, server, host)
}

#[test]
fn scripts_define_effects_whole_and_a_bad_one_is_an_error() {
    let (_fixture, server, mut host) = host();
    let none = "unsupported";
    assert_eq!(
        run(&mut host, "off"),
        [vec![
            json!("off"),
            json!(none),
            json!(false),
            Value::Null,
            json!(none),
            json!(none),
            json!(none),
            json!(none),
            Value::Null,
        ]]
    );
    server.set_voice(30.0).unwrap();
    let effect = |highpass: u16, lowpass: u16, room: u8, fade: f64| {
        json!({ "highpass": highpass, "lowpass": lowpass, "drive": 0, "noise": 0, "squelch": 0,
            "reverb": 0, "room": room, "fade": fade, "volume": 100 })
    };
    assert_eq!(
        run(&mut host, "define"),
        [vec![
            json!("define"),
            json!("ok"),
            // Every key, those left out neutral, the fade in hundredths.
            effect(350, 3_000, 50, 0.5),
            json!("ok"),
            // The whole definition is replaced, not merged.
            json!({ "radio": effect(0, 0, 70, 1.0) }),
            json!(true),
            json!(false),
            Value::Null,
        ]]
    );
    let bad = run(&mut host, "bad").remove(0);
    assert_eq!(bad[1..], vec![json!(true); 12]);
    assert_eq!(
        run(&mut host, "full"),
        [vec![json!("full"), json!(64), json!("ok")]]
    );
    host.stop_all();
}

#[test]
fn a_script_s_bounds_are_those_the_games_check() {
    let (_fixture, server, mut host) = host();
    server.set_voice(30.0).unwrap();
    // What the wire takes for one number, the others neutral; the fade in hundredths.
    let taken = |key: &str, value: f64| {
        let mut effect = serde_json::to_value(VoiceEffect::neutral(1)).unwrap();
        let scale = if key == "fade" { 100.0 } else { 1.0 };
        effect[key] = json!((value * scale).round() as u16);
        serde_json::from_value::<VoiceEffect>(effect).is_ok_and(|effect| effect.checked().is_ok())
    };
    let edges: [(&str, &[f64]); 9] = [
        ("highpass", &[0.0, 1.0, 19.0, 20.0, 8_000.0, 8_001.0]),
        ("lowpass", &[0.0, 1.0, 99.0, 100.0, 20_000.0, 20_001.0]),
        ("drive", &[0.0, 100.0, 101.0]),
        ("noise", &[0.0, 100.0, 101.0]),
        ("squelch", &[0.0, 100.0, 101.0]),
        ("reverb", &[0.0, 100.0, 101.0]),
        ("room", &[0.0, 100.0, 101.0]),
        ("fade", &[0.24, 0.25, 4.0, 4.01]),
        ("volume", &[0.0, 200.0, 201.0]),
    ];
    for (key, values) in edges {
        for value in values {
            assert_eq!(
                run(&mut host, &format!("try {key} {value}")),
                [vec![json!("try"), json!(taken(key, *value))]],
                "{key} {value}"
            );
        }
    }
    host.stop_all();
}

#[test]
fn scripts_assign_effects_and_read_which_one_plays() {
    let (_fixture, server, mut host) = host();
    server.set_voice(30.0).unwrap();
    let row = |name: &str, values: &[Value]| {
        let mut row = vec![json!(name)];
        row.extend_from_slice(values);
        row
    };
    let (ok, no) = (json!("ok"), Value::Null);
    assert_eq!(
        run(&mut host, "assign"),
        [
            row(
                "assign",
                &[
                    ok.clone(),
                    json!("radio"),
                    ok.clone(),
                    json!("mask"),
                    json!("mask"),
                    json!("radio"),
                    no.clone(),
                ]
            ),
            row(
                "ears",
                &[
                    ok.clone(),
                    json!(["dull", "near"]),
                    json!("dull"),
                    json!("radio"),
                    ok.clone(),
                    json!(["dull", "all"]),
                    json!("dull"),
                ]
            ),
            row(
                "pair",
                &[
                    no.clone(),
                    ok.clone(),
                    json!(false),
                    no.clone(),
                    ok.clone(),
                    json!("other"),
                    ok.clone(),
                    json!("dull"),
                ]
            ),
            row(
                "clear",
                &[ok.clone(), no.clone(), ok.clone(), no, json!("mask")]
            ),
            row(
                "unknown",
                &[
                    "invalid", "invalid", "invalid", "invalid", "invalid", "gone", "gone", "gone"
                ]
                .map(|why| json!(why))
            ),
        ]
    );
    // A player who leaves takes theirs with them.
    host.players(vec![player(1)]);
    let kept = server
        .shared
        .voice_talk(|talk| talk.effects.speaker(2).map(str::to_owned));
    assert_eq!(kept, Some(None));
    host.stop_all();
}

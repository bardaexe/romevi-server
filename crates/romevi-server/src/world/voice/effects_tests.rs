// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// The listener and the speaker of these tests.
const EAR: u64 = 1;
const MOUTH: u64 = 2;
const RADIO: &str = "police";

fn plain() -> VoiceEffect {
    VoiceEffect::neutral(NO_EFFECT)
}

/// Effects of these names, their ids counting from 1.
fn with(names: &[&str]) -> Effects {
    let mut effects = Effects::default();
    for name in names {
        effects.define(name, plain()).unwrap();
    }
    effects
}

fn id(effects: &Effects, name: &str) -> Option<u8> {
    effects.defined().get(name).map(|effect| effect.id)
}

#[test]
fn a_name_keeps_the_lowest_free_id_until_it_is_removed() {
    let mut effects = with(&["radio", "phone", "hall"]);
    assert_eq!(id(&effects, "phone"), Some(2));
    let louder = VoiceEffect {
        volume: 130,
        ..plain()
    };
    effects.define("phone", louder).unwrap();
    assert_eq!(effects.defined()["phone"], VoiceEffect { id: 2, ..louder });
    assert!(effects.remove("radio"));
    assert!(!effects.remove("radio"));
    effects.define("mask", plain()).unwrap();
    assert_eq!(id(&effects, "mask"), Some(1));
    let Order::VoiceEffects(table) = effects.order() else {
        panic!("another order");
    };
    let ids: Vec<u8> = table.effects.iter().map(|effect| effect.id).collect();
    assert_eq!(ids, [1, 2, 3]);
}

#[test]
fn a_bad_definition_and_one_too_many_are_refused() {
    let mut effects = Effects::default();
    assert!(effects.is_empty());
    let loud = VoiceEffect {
        volume: 201,
        ..plain()
    };
    assert_eq!(effects.define("loud", loud), Err(Refused::Invalid));
    assert_eq!(effects.define("two words", plain()), Err(Refused::Invalid));
    assert!(effects.is_empty());
    for number in 0..MAX_EFFECTS {
        effects.define(&format!("e{number}"), plain()).unwrap();
    }
    assert_eq!(effects.define("more", plain()), Err(Refused::Full));
    // One of those there may still change, and the whole table fits a packet.
    assert_eq!(effects.define("e0", plain()), Ok(()));
    let packet = romevi_session::packet::ToClient::Order(effects.order()).encode();
    assert!(packet.unwrap().len() < romevi_session::packet::MAX_PACKET);
}

#[test]
fn only_a_known_effect_is_assigned_and_it_comes_back_with_its_name() {
    let mut effects = with(&["radio"]);
    let unknown = Err(Refused::Invalid);
    assert_eq!(effects.set_channel(RADIO, Some("hall")), unknown);
    assert_eq!(effects.set_channel("two words", Some("radio")), unknown);
    assert_eq!(effects.set_speaker(MOUTH, Some("hall")), unknown);
    assert_eq!(
        effects.set_listener(EAR, Some(("hall", Scope::All))),
        unknown
    );
    let named = |name: &str| Some(Pair::Named(name.to_owned()));
    assert_eq!(effects.set_pair(EAR, MOUTH, named("hall")), unknown);
    assert_eq!(effects.set_pair(EAR, EAR, Some(Pair::Plain)), unknown);
    assert_eq!(effects.set_pair(0, MOUTH, Some(Pair::Plain)), unknown);

    effects.set_channel(RADIO, Some("radio")).unwrap();
    effects.set_speaker(MOUTH, Some("radio")).unwrap();
    effects.set_pair(EAR, MOUTH, named("radio")).unwrap();
    assert_eq!(
        (effects.heard_on(EAR, RADIO), effects.heard_near(EAR, MOUTH)),
        (1, 1)
    );
    assert!(effects.remove("radio"));
    assert_eq!(effects.channel(RADIO), None);
    assert_eq!(effects.speaker(MOUTH), None);
    assert_eq!(effects.pair(EAR, MOUTH), None);
    assert_eq!(
        (effects.heard_on(EAR, RADIO), effects.heard_near(EAR, MOUTH)),
        (NO_EFFECT, NO_EFFECT)
    );
    effects.define("other", plain()).unwrap();
    effects.define("radio", plain()).unwrap();
    assert_eq!(
        (effects.heard_on(EAR, RADIO), effects.heard_near(EAR, MOUTH)),
        (2, 2)
    );
    // None clears.
    effects.set_channel(RADIO, None).unwrap();
    effects.set_speaker(MOUTH, None).unwrap();
    effects.set_pair(EAR, MOUTH, None).unwrap();
    assert_eq!(effects.channel(RADIO), None);
    assert_eq!(effects.named_near(EAR, MOUTH), None);
}

/// What is set in one case: the pair's (`Some(None)`: plain), the listener's with its scope,
/// the speaker's and the channel's effect, then what plays near and on the channel.
type Case = (
    Option<Option<&'static str>>,
    Option<(&'static str, Scope)>,
    bool,
    bool,
    Option<&'static str>,
    Option<&'static str>,
);

#[test]
fn one_effect_plays_the_nearest_to_the_ear() {
    const PAIR: Option<&str> = Some("pair");
    const EARS: Option<&str> = Some("ears");
    const VOICE: Option<&str> = Some("voice");
    const CHANNEL: Option<&str> = Some("channel");
    let near = Some(("ears", Scope::Near));
    let all = Some(("ears", Scope::All));
    let cases: [Case; 14] = [
        (None, None, false, false, None, None),
        (Some(PAIR), None, false, false, PAIR, None),
        (Some(None), None, false, false, None, None),
        (None, near, false, false, EARS, None),
        (None, all, false, false, EARS, EARS),
        (None, None, true, false, VOICE, None),
        (None, None, false, true, None, CHANNEL),
        (Some(PAIR), all, true, true, PAIR, EARS),
        (Some(None), near, true, true, None, CHANNEL),
        (Some(PAIR), None, true, true, PAIR, CHANNEL),
        (Some(None), None, true, false, None, None),
        (None, near, true, true, EARS, CHANNEL),
        (None, all, true, true, EARS, EARS),
        (None, None, true, true, VOICE, CHANNEL),
    ];
    for (index, (pair, ears, voice, channel, heard_near, heard_on)) in cases.into_iter().enumerate()
    {
        let mut effects = with(&["pair", "ears", "voice", "channel"]);
        let pair = pair.map(|name| name.map_or(Pair::Plain, |name| Pair::Named(name.into())));
        effects.set_pair(EAR, MOUTH, pair).unwrap();
        effects.set_listener(EAR, ears).unwrap();
        effects
            .set_speaker(MOUTH, voice.then_some("voice"))
            .unwrap();
        effects
            .set_channel(RADIO, channel.then_some("channel"))
            .unwrap();
        assert_eq!(
            effects.named_near(EAR, MOUTH),
            heard_near,
            "near, case {index}"
        );
        assert_eq!(effects.named_on(EAR, RADIO), heard_on, "on, case {index}");
        let of = |name: Option<&str>| name.map_or(NO_EFFECT, |name| id(&effects, name).unwrap());
        assert_eq!(effects.heard_near(EAR, MOUTH), of(heard_near));
        assert_eq!(effects.heard_on(EAR, RADIO), of(heard_on));
        // Another listener has none of the first one's.
        assert_eq!(effects.named_near(9, MOUTH), voice.then_some("voice"));
    }
}

#[test]
fn a_leaver_takes_their_effects_and_channels_have_a_limit() {
    let mut effects = with(&["dull"]);
    effects.set_speaker(MOUTH, Some("dull")).unwrap();
    effects
        .set_listener(MOUTH, Some(("dull", Scope::Near)))
        .unwrap();
    effects.set_pair(EAR, MOUTH, Some(Pair::Plain)).unwrap();
    effects.set_pair(MOUTH, EAR, Some(Pair::Plain)).unwrap();
    effects.set_pair(EAR, 3, Some(Pair::Plain)).unwrap();
    effects.forget(MOUTH);
    assert!(effects.speakers.is_empty() && effects.listeners.is_empty());
    assert_eq!(effects.pairs.keys().collect::<Vec<_>>(), [&(EAR, 3)]);

    for number in 0..MAX_CHANNEL_EFFECTS {
        effects
            .set_channel(&format!("c{number}"), Some("dull"))
            .unwrap();
    }
    assert_eq!(
        effects.set_channel("more", Some("dull")),
        Err(Refused::Full)
    );
    effects.set_channel("c0", Some("dull")).unwrap();
    effects.set_channel("c0", None).unwrap();
    effects.set_channel("more", Some("dull")).unwrap();
}

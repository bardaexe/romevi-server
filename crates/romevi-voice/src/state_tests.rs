// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const HELD: Talk = Talk {
    key_held: true,
    in_front: true,
};
const RELEASED: Talk = Talk {
    key_held: false,
    in_front: true,
};

#[test]
fn the_talk_key_survives_position_loss() {
    let voice = Voice::new();
    let run = voice.started("talk".into());
    let start = Instant::now();
    voice.set_talk(HELD, start);
    assert_eq!(voice.status().capture, Capture::Opening);
    assert!(voice.capturing(start).is_some());
    voice.sending(run, 42, true);
    for i in 0..100 {
        voice.update_scene(Scene {
            position: [i as f32, 0.0, 0.0],
            ..Scene::default()
        });
        assert!(voice.fresh_scene(Instant::now()).is_some());
        voice.clear_scene();
    }
    let status = voice.status();
    assert!(status.held && status.transmitting && status.enabled);
    assert_eq!(status.capture, Capture::Recording(42));
    assert!(voice.fresh_scene(Instant::now()).is_none());
    assert_eq!(voice.sign(start), Some(Sign::Talking));

    voice.set_talk(RELEASED, start);
    let status = voice.status();
    assert!(!status.held && !status.transmitting);
    assert_eq!(status.capture, Capture::Idle);
    assert!(voice.capturing(start).is_none());
    assert_eq!(voice.sign(start), None);

    // After a stop, a late worker changes nothing.
    voice.set_talk(HELD, start);
    voice.stopped();
    voice.say(run, "late".into());
    voice.sending(run, 10, true);
    assert_eq!(voice.status(), Status::default());
    assert!(voice.capturing(start).is_none());
}

#[test]
fn the_talk_lease_runs_out_exactly() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    voice.set_talk(HELD, start);
    assert!(
        voice
            .capturing(start + TALK_LEASE - Duration::from_millis(1))
            .is_some()
    );
    assert!(voice.capturing(start + TALK_LEASE).is_none());
    // Not in front: closed, whatever the key.
    voice.set_talk(
        Talk {
            key_held: true,
            in_front: false,
        },
        start,
    );
    assert!(voice.capturing(start).is_none());
}

#[test]
fn the_open_microphone_needs_its_sign() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    assert!(voice.set_settings(Settings {
        mode: Mode::OpenMicrophone,
        ..Settings::default()
    }));
    voice.set_talk(RELEASED, start);
    assert_eq!(voice.sign(start), Some(Sign::Listening));
    // The sign is not drawn yet: the microphone stays closed.
    assert!(voice.capturing(start).is_none());
    voice.set_badge_shown(true);
    let how = voice.capturing(start).unwrap();
    assert!(how.open_microphone && !how.key_held);
    voice.set_badge_shown(false);
    assert!(voice.capturing(start).is_none());
    // Push to talk does not need the sign.
    voice.set_settings(Settings::default());
    voice.set_talk(HELD, start);
    assert!(voice.capturing(start).is_some());
}

#[test]
fn a_settings_change_raises_the_revision_once() {
    let voice = Voice::new();
    let (settings, first) = voice.settings();
    assert_eq!(settings, Settings::default());
    assert!(!voice.set_settings(Settings::default()));
    let louder = Settings {
        volume_percent: 150,
        ..Settings::default()
    };
    assert!(voice.set_settings(louder.clone()));
    assert!(!voice.set_settings(louder.clone()));
    assert_eq!(voice.settings(), (louder, first + 1));
}

#[test]
fn a_scene_goes_stale() {
    let voice = Voice::new();
    voice.update_scene(Scene::default());
    let now = Instant::now();
    assert!(voice.fresh_scene(now).is_some());
    assert!(voice.fresh_scene(now + SCENE_FRESH).is_none());
}

#[test]
fn speakers_are_heard_lately_for_a_while() {
    let voice = Voice::new();
    let start = Instant::now();
    voice.heard(said(7, false), start);
    voice.heard(said(3, false), start + Duration::from_millis(100));
    assert_eq!(
        voice.heard_recently(start + Duration::from_millis(200)),
        [3, 7]
    );
    assert_eq!(voice.heard_recently(start + STILL_TALKING), [3]);
    for id in 0..MAX_HEARD as u64 + 10 {
        voice.heard(said(100 + id, false), start);
    }
    assert_eq!(voice.lock().heard.len(), MAX_HEARD);
}

#[test]
fn counts_are_read_and_subtracted() {
    let voice = Voice::new();
    let before = voice.counters();
    Counters::add(&voice.counting().sent);
    Counters::add(&voice.counting().sent);
    Counters::add(&voice.counting().late);
    let since = voice.counters().since(&before);
    assert_eq!((since.sent, since.late, since.captured), (2, 1, 0));
    assert!(!since.is_empty());
    assert!(voice.counters().since(&voice.counters()).is_empty());
}

#[test]
fn levels_are_peaks() {
    assert_eq!(level(&[0.0, 0.0]), 0);
    assert_eq!(level(&[0.1, -0.5]), 50);
    assert_eq!(level(&[-1.0]), 100);
    assert_eq!(level(&[2.0, f32::NAN]), 100);
}

#[test]
fn a_script_mutes_or_turns_a_player_up_or_down_here() {
    let voice = Voice::new();
    assert_eq!(voice.hearing(4), Hearing::default());
    let quiet = Hearing {
        muted: false,
        volume: 30,
    };
    assert!(voice.set_hearing(4, quiet));
    assert_eq!(voice.hearing(4), quiet);
    assert!(!voice.set_hearing(
        4,
        Hearing {
            muted: false,
            volume: MAX_VOLUME + 1
        }
    ));
    assert!(!voice.set_hearing(0, quiet), "no player");
    // Back to the default: nothing is kept.
    assert!(voice.set_hearing(4, Hearing::default()));
    assert!(voice.hearings().is_empty());
    for speaker in 1..=MAX_LOCAL_HEARING as u64 {
        assert!(voice.set_hearing(speaker, quiet));
    }
    let one_more = MAX_LOCAL_HEARING as u64 + 1;
    assert!(!voice.set_hearing(one_more, quiet));
    assert!(voice.set_hearing(
        1,
        Hearing {
            muted: true,
            volume: 30
        }
    ));
    voice.forget_hearing();
    assert!(voice.hearings().is_empty());
}

#[test]
fn the_effects_are_replaced_whole_and_forgotten() {
    use romevi_session::voice_effect::{VoiceEffect, VoiceEffects};
    let voice = Voice::new();
    assert_eq!(voice.effects().count(), 0);
    let table = |ids: &[u8]| {
        Table::new(&VoiceEffects {
            effects: ids.iter().map(|id| VoiceEffect::neutral(*id)).collect(),
        })
    };
    voice.set_effects(table(&[1, 2]));
    voice.set_effects(table(&[3]));
    assert_eq!(*voice.effects(), table(&[3]));
    // Voice stopping and starting again on the same server keeps them.
    voice.stopped();
    assert_eq!(voice.effects().count(), 1);
    voice.forget_effects();
    assert_eq!(voice.effects().count(), 0);
}

/// A recording that keeps nothing: whether it listens, and whether it was told of a failure.
#[derive(Default)]
struct Nowhere {
    deaf: AtomicBool,
    lost: AtomicBool,
}

impl RecordSink for Nowhere {
    fn listens(&self, _now: Instant) -> bool {
        !self.deaf.load(Ordering::Relaxed)
    }

    fn lost(&self, _why: Lost) {
        self.lost.store(true, Ordering::Relaxed);
    }

    fn frame(&self, _at: Instant, _samples: &[f32]) {}
}

#[test]
fn a_recording_opens_the_microphone_without_sending_anything_live() {
    let voice = Voice::new();
    let run = voice.started("talk".into());
    let start = Instant::now();
    voice.set_talk(RELEASED, start);
    assert!(voice.capturing(start).is_none());
    let sink = Arc::new(Nowhere::default());
    voice.set_recording(Some(sink.clone()));
    let how = voice.capturing(start).unwrap();
    assert!(
        !how.key_held && !how.open_microphone,
        "nothing goes out live"
    );
    let mut sent = 0;
    crate::stages::CaptureStage::frame(
        &mut crate::stages::Plain,
        start,
        vec![0.5; crate::FRAME_SAMPLES],
        &how,
        &mut |_, _| sent += 1,
    );
    assert_eq!(sent, 0);
    // Away from the game, the key does not talk, and the recording still listens.
    voice.set_talk(
        Talk {
            key_held: true,
            in_front: false,
        },
        start,
    );
    assert!(!voice.capturing(start).unwrap().key_held);
    // With the key held in front, it talks too.
    voice.set_talk(HELD, start);
    assert!(voice.capturing(start).unwrap().key_held);
    // While it does not listen (its sign is out of sight), the microphone closes.
    voice.set_talk(RELEASED, start);
    sink.deaf.store(true, Ordering::Relaxed);
    assert!(voice.capturing(start).is_none());
    sink.deaf.store(false, Ordering::Relaxed);
    // A microphone that does not open is told to it.
    voice.capture_failed(run, "refused".into());
    assert!(sink.lost.load(Ordering::Relaxed));
    voice.set_recording(None);
    voice.set_talk(RELEASED, start);
    assert!(voice.capturing(start).is_none());
    // Voice off: no recording either.
    voice.set_recording(Some(Arc::new(Nowhere::default())));
    voice.stopped();
    assert!(voice.capturing(start).is_none());
}

/// A frame of `speaker` with a voice in it.
fn said(speaker: u64, recorded: bool) -> Spoken {
    Spoken {
        speaker,
        recorded,
        voice: true,
    }
}

#[test]
fn who_only_holds_the_talk_key_does_not_speak() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    let silent = Spoken {
        voice: false,
        ..said(4, false)
    };
    voice.heard(silent, start);
    assert_eq!(voice.speaking(start), []);
    assert_eq!(voice.heard_recently(start), [4], "their frames play");
    // Speech, then the key still held in silence: it ends after the hold, not between two words.
    voice.heard(said(4, false), start);
    let word = start + speech::VOICE_HOLD / 2;
    voice.heard(silent, word);
    assert_eq!(voice.speaking(word), [(4, false)]);
    let over = start + speech::VOICE_HOLD;
    voice.heard(silent, over);
    assert_eq!(voice.speaking(over), []);
}

#[test]
fn the_players_own_held_key_is_no_speech_either() {
    let voice = Voice::new();
    let run = voice.started("talk".into());
    let start = Instant::now();
    voice.sending(run, 0, true);
    assert_eq!(voice.sign(start), Some(Sign::Talking), "it goes out");
    assert_eq!(voice.speaking_self(start), None);
    voice.own_voice(start);
    assert_eq!(voice.speaking_self(start), Some(false));
    assert_eq!(voice.speaking_self(start + speech::VOICE_HOLD), None);
}

#[test]
fn who_speaks_right_now_says_whether_it_is_recorded() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    voice.heard(said(4, true), start);
    voice.heard(said(3, false), start);
    assert_eq!(voice.speaking(start), [(3, false), (4, true)]);
    voice.heard(said(4, false), start + SPEAKS_NOW / 2);
    let later = start + SPEAKS_NOW;
    assert_eq!(voice.speaking(later), [(4, false)], "the last frame counts");
    assert_eq!(
        voice.heard_recently(later),
        [3, 4],
        "a little longer for others"
    );
    voice.set_settings(Settings {
        volume_percent: 0,
        ..Settings::default()
    });
    assert_eq!(voice.speaking(later), [], "the player hears nobody");
}

#[test]
fn who_talks_here_is_who_was_played_lately_in_order() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    voice.heard(said(9, false), start);
    voice.heard(said(2, false), start);
    let still = start + STILL_TALKING - Duration::from_millis(1);
    assert_eq!(voice.talking_here(still), [2, 9]);
    assert!(voice.talking_here(start + STILL_TALKING).is_empty());
    // A pause between words is no stop: the frames of silence still play.
    let silent = Spoken {
        voice: false,
        ..said(2, false)
    };
    voice.heard(silent, still);
    assert_eq!(voice.talking_here(start + STILL_TALKING), [2]);
}

#[test]
fn nobody_talks_here_while_the_player_hears_nobody() {
    let voice = Voice::new();
    voice.started("talk".into());
    let start = Instant::now();
    voice.heard(said(5, false), start);
    voice.set_settings(Settings {
        volume_percent: 0,
        ..Settings::default()
    });
    assert!(voice.talking_here(start).is_empty());
    voice.set_settings(Settings::default());
    assert_eq!(voice.talking_here(start), [5]);
    voice.stopped();
    assert!(voice.talking_here(start).is_empty(), "voice stopped");
}

#[test]
fn the_player_talks_exactly_while_the_sign_says_so() {
    let voice = Voice::new();
    let start = Instant::now();
    assert!(!voice.talking_self(start), "voice is off");
    let run = voice.started("talk".into());
    voice.set_settings(Settings {
        mode: Mode::OpenMicrophone,
        ..Settings::default()
    });
    voice.set_talk(RELEASED, start);
    assert_eq!(voice.sign(start), Some(Sign::Listening));
    assert!(!voice.talking_self(start), "listening is not talking");
    voice.sending(run, 30, true);
    assert_eq!(voice.sign(start), Some(Sign::Talking));
    assert!(voice.talking_self(start));
    voice.sending(run, 30, false);
    assert!(!voice.talking_self(start));
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Proximity voice in the game (`romevi_voice`): the player talks while the talk key is held (or,
//! if they chose it in the launcher, whenever they speak, with an "OPEN MIC" sign showing), and
//! hears the players the server says they hear, placed where they stand.
//!
//! - the session thread gives voice its seat's lane ([`seated`], [`left`]) and runs the
//!   settings thread ([`start`]), which asks the launcher for the player's settings and starts
//!   or stops the engine;
//! - each input poll says whether the talk key is held ([`keys`]);
//! - each frame says where everyone is and gets the sign to show ([`frame`], [`badge_shown`]);
//! - an in-game function changes how this game plays another player, and reads who talks here
//!   ([`local`]);
//! - a recording of the microphone gets every frame while it runs ([`record_to`]), and one of the game
//!   the voices that may be in it ([`heard_by`]);
//! - the server's voice effects go to the engine as they come ([`receive_effects`]).
//!
//! The speech chain itself (noise suppression, levelling, the open microphone's gate) is
//! [`speech`], under the GPL (each of its files names where it comes from).

mod carrier;
mod effects;
mod report;
mod run;
mod scene;
mod settings;
mod speech;
mod talk;
mod talking;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

use romevi_link::VoiceLane;
use romevi_session::datagram::voice::local as calls;
use romevi_session::{PlayerId, Transform};
use romevi_voice::state::{Sign, Voice};
use serde_json::Value;

pub(crate) use effects::receive as receive_effects;
pub(crate) use run::start;
pub(crate) use scene::Listener;

/// The voice the game, its input poll and the voice's workers share.
pub(crate) static VOICE: LazyLock<Arc<Voice>> = LazyLock::new(|| Arc::new(Voice::new()));
/// The seat's voice lane.
static CARRIER: carrier::Carrier = carrier::Carrier::new();
/// The talk key, as the settings say.
static TALK_KEY: AtomicU32 = AtomicU32::new(settings::DEFAULT_TALK_KEY);
/// The talk key between polls.
static TALKING: Mutex<talk::Talking> = Mutex::new(talk::Talking::new());
/// The open microphone was paused because its sign could not be drawn (logged once each time).
static PAUSED: AtomicBool = AtomicBool::new(false);

/// The game has a seat on the server (again): voice goes over this connection's lane.
pub(crate) fn seated(lane: VoiceLane) {
    CARRIER.seated(lane);
}

/// The game left the server: nothing carries voice, and how it played that server's players and
/// that server's effects are forgotten.
pub(crate) fn left() {
    CARRIER.left();
    VOICE.forget_hearing();
    VOICE.forget_effects();
}

/// One input poll: its virtual keys, whether the game is not in front (or its menu is open),
/// and whether a page has the keyboard.
pub(crate) fn keys(held: &[u32], blocked: bool, page_has_keyboard: bool) {
    let key = TALK_KEY.load(Ordering::Relaxed);
    let talk = TALKING.lock().unwrap_or_else(PoisonError::into_inner).poll(
        held,
        blocked,
        page_has_keyboard,
        key,
    );
    let was = VOICE.status().held;
    VOICE.set_talk(talk, Instant::now());
    if talk.key_held != was {
        let sent = VOICE.counters().sent;
        tracing::debug!(
            "voice: talk key {} ({sent} frames sent so far)",
            if talk.key_held { "down" } else { "up" }
        );
    }
}

/// One frame: where the listener and the other players are (none while not in the server's
/// world), and the sign to show over the picture.
pub(crate) fn frame(
    in_world: bool,
    listener: Option<&Listener>,
    others: &[(PlayerId, Transform)],
) -> Option<Sign> {
    match scene::scene(listener.filter(|_| in_world), others) {
        Some(scene) => VOICE.update_scene(scene),
        None => VOICE.clear_scene(),
    }
    VOICE.sign(Instant::now())
}

/// Whether the sign was drawn lately: the open microphone listens only while it shows.
pub(crate) fn badge_shown(shown: bool) {
    VOICE.set_badge_shown(shown);
    let listening = VOICE.sign(Instant::now()) == Some(Sign::Listening);
    let paused = listening && !shown;
    if PAUSED.swap(paused, Ordering::Relaxed) != paused && paused {
        tracing::info!("voice: open microphone paused (its sign cannot be drawn)");
    }
}

/// Whether voice runs now (the server has it and the player turned it on): a recording of the
/// microphone is made only then.
pub(crate) fn running() -> bool {
    VOICE.status().enabled
}

/// Whether the microphone the player chose (or Windows' default, if they chose none) is there for a
/// recording; none until the voice looked, a moment after the first call.
pub(crate) fn recording_microphone() -> Option<bool> {
    VOICE.recording_microphone()
}

/// Where a recording of the microphone goes from now on (`crate::capture`); none ends it.
pub(crate) fn record_to(sink: Option<Arc<dyn romevi_voice::stages::RecordSink>>) {
    VOICE.set_recording(sink);
}

/// Where a recording of the game gets the voices from now on: what the player hears of those who let
/// the server record them, and what the player says; none ends it.
pub(crate) fn heard_by(sink: Option<Arc<dyn romevi_voice::stages::HeardSink>>) {
    VOICE.set_heard_sink(sink);
}

/// The players whose speech this game plays right now, for their faces: each with whether it goes into the
/// recording of the game under way.
pub(crate) fn speaking(now: Instant) -> Vec<(u64, bool)> {
    VOICE.speaking(now)
}

/// The same of the local player's own speech, while it goes out.
pub(crate) fn speaking_self(now: Instant) -> Option<bool> {
    VOICE.speaking_self(now)
}

/// One of the game's voice calls an in-game function makes
/// (`romevi_session::datagram::voice::local`): its answer, or why not.
pub(crate) fn local(call: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    match call {
        calls::TALKING => talking::is_talking(args),
        calls::TALKERS => Ok(talking::talkers()),
        _ => hearing(call, args),
    }
}

/// A call about how this game hears another player (never the local player, id 0).
fn hearing(call: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let player = args
        .first()
        .and_then(Value::as_u64)
        .filter(|id| *id != 0)
        .ok_or("argument 1 (player) must be a player's id")?;
    let mut hearing = VOICE.hearing(player);
    match call {
        calls::SET_MUTED => {
            hearing.muted = args
                .get(1)
                .and_then(Value::as_bool)
                .ok_or("argument 2 (muted) must be true or false")?;
            Ok(vec![VOICE.set_hearing(player, hearing).into()])
        }
        calls::MUTED => Ok(vec![hearing.muted.into()]),
        calls::SET_VOLUME => {
            hearing.volume = args
                .get(1)
                .and_then(Value::as_u64)
                .and_then(|percent| u8::try_from(percent).ok())
                .ok_or("argument 2 (percent) must be a whole number from 0 to 200")?;
            Ok(vec![VOICE.set_hearing(player, hearing).into()])
        }
        calls::VOLUME => Ok(vec![hearing.volume.into()]),
        _ => Err("this game has no such voice call".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_in_game_function_mutes_and_turns_down_a_player_here() {
        let player = 987_654;
        assert_eq!(
            local(calls::MUTED, &[json!(player)]),
            Ok(vec![json!(false)])
        );
        assert_eq!(
            local(calls::SET_MUTED, &[json!(player), json!(true)]),
            Ok(vec![json!(true)])
        );
        assert_eq!(local(calls::MUTED, &[json!(player)]), Ok(vec![json!(true)]));
        assert_eq!(
            local(calls::SET_VOLUME, &[json!(player), json!(40)]),
            Ok(vec![json!(true)])
        );
        assert_eq!(local(calls::VOLUME, &[json!(player)]), Ok(vec![json!(40)]));
        // Out of bounds: refused, nothing changes.
        assert_eq!(
            local(calls::SET_VOLUME, &[json!(player), json!(201)]),
            Ok(vec![json!(false)])
        );
        assert!(local(calls::SET_VOLUME, &[json!(player), json!(-1)]).is_err());
        assert!(local(calls::MUTED, &[json!(0)]).is_err());
        assert!(local(calls::SET_MUTED, &[json!(player)]).is_err());
        assert!(local(99, &[json!(player)]).is_err());
        left();
        assert_eq!(local(calls::VOLUME, &[json!(player)]), Ok(vec![json!(100)]));
    }

    #[test]
    fn an_in_game_function_reads_who_talks_here() {
        // Voice does not run in a test: nobody talks, not even the player.
        assert_eq!(local(calls::TALKING, &[json!(0)]), Ok(vec![json!(false)]));
        assert_eq!(
            local(calls::TALKING, &[json!(123_456)]),
            Ok(vec![json!(false)])
        );
        assert_eq!(local(calls::TALKERS, &[json!(0)]), Ok(vec![json!([])]));
        assert!(local(calls::TALKING, &[json!("someone")]).is_err());
        assert!(local(calls::TALKING, &[]).is_err());
        // The calls about hearing a player still refuse the local player.
        for call in [
            calls::SET_MUTED,
            calls::MUTED,
            calls::SET_VOLUME,
            calls::VOLUME,
        ] {
            assert!(local(call, &[json!(0), json!(true)]).is_err());
        }
        assert!(local(99, &[json!(0)]).is_err());
    }
}

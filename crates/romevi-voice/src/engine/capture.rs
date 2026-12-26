// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The capture worker: the microphone is open only while [`Voice`](crate::state::Voice) says it
//! should be. Each frame goes through the game's capture stage; what the stage lets out is
//! encoded and sent from here at once. A recording gets a frame only from its own microphone
//! ([`crate::microphone`]); voice chat goes on without it.
use std::{
    thread,
    time::{Duration, Instant},
};

use super::{STALE, Worker};
use crate::{
    client::{Client, Transport},
    codec::Encoder,
    microphone::{Microphones, OpenMicrophone, Opened},
    packet::Packet,
    speech::has_voice,
    stages::{CaptureStage, Capturing},
    state::{Choice, Counters, level},
};

/// How often an idle worker looks at the talk key again.
const IDLE: Duration = Duration::from_millis(10);
/// After the microphone failed, how soon it is tried again once the key was let go.
const RETRY_AFTER: Duration = Duration::from_secs(1);
/// The magnitude of the loudest 16-bit sample, the microphone's full scale.
const SAMPLE_FULL_SCALE: f32 = 32_768.0;

/// The open microphone and the device the player had chosen when it opened.
struct Open {
    device: Box<dyn OpenMicrophone>,
    chosen: Option<Choice>,
}

impl Open {
    /// Which microphone this is now, as one of the player's own choice; none when it only stands
    /// in for that.
    fn named(&self, microphones: &mut dyn Microphones) -> Option<String> {
        match self.device.opened() {
            Opened::Chosen(name) => Some(name.clone()),
            Opened::Default => microphones.named(None),
            Opened::StandIn => None,
        }
    }
}

/// Whether what is said may go to other players now: else the microphone is open for a recording
/// alone.
fn live(how: &Capturing) -> bool {
    how.key_held || how.open_microphone
}

/// Every frame sent takes the next number, whether or not it reaches the server. A datagram's
/// sequence is never 0.
struct Numbers(u32);

impl Numbers {
    fn next(&mut self) -> u32 {
        let number = self.0;
        self.0 = self.0.wrapping_add(1).max(1);
        number
    }
}

pub(super) fn record<T: Transport>(
    worker: &Worker,
    client: &Client<T>,
    mut stage: Box<dyn CaptureStage>,
    microphones: &mut dyn Microphones,
) {
    let mut encoder = match Encoder::new() {
        Ok(encoder) => encoder,
        Err(error) => {
            fail(worker, format!("Voice cannot encode speech: {error}."));
            return;
        }
    };
    let mut open: Option<Open> = None;
    let mut numbers = Numbers(1);
    // After a failure, nothing is captured until the talk key is let go (and a while passed).
    let mut failed: Option<Instant> = None;
    let mut last: Option<Capturing> = None;
    while !worker.stopping() {
        let now = Instant::now();
        say_which(worker, microphones);
        let how = worker.voice.capturing(now).filter(|_| failed.is_none());
        let Some(how) = how else {
            if open.take().is_some() || last.take().is_some() {
                stage.reset();
                worker.voice.idle(worker.run);
            }
            failed = failed.filter(|at| {
                worker.voice.status().held || now.saturating_duration_since(*at) < RETRY_AFTER
            });
            thread::sleep(IDLE);
            continue;
        };
        if last.is_some_and(|last| last.open_microphone != how.open_microphone) {
            stage.reset();
        }
        last = Some(how);
        if !live(&how) && !may_open(worker, open.as_ref(), microphones) {
            continue;
        }
        let frame = match read(worker, &mut open, live(&how), microphones) {
            Ok(frame) => frame,
            Err(_) if !still_there(worker, microphones) && !live(&how) => {
                open = None;
                stage.reset();
                continue;
            }
            Err(message) => {
                fail(worker, message);
                open = None;
                stage.reset();
                failed = Some(now);
                continue;
            }
        };
        Counters::add(&worker.voice.counting().captured);
        let at = Instant::now();
        // Let go while this frame was recorded: it is not sent.
        let Some(how) = worker.voice.capturing(at) else {
            continue;
        };
        let named = match &open {
            Some(open) if worker.voice.records() => open.named(microphones),
            _ => None,
        };
        let heard = (at, frame, named.as_deref());
        let chain = (&mut encoder, &mut numbers);
        hand_on(worker, client, stage.as_mut(), heard, &how, chain);
    }
}

/// Answers which microphone a recording would take, if that is asked. Nothing is opened for it.
fn say_which(worker: &Worker, microphones: &mut dyn Microphones) {
    if worker.voice.microphone_asked() {
        let named = microphones.named(worker.voice.settings().0.input.as_ref());
        worker.voice.microphone_named(named);
    }
}

/// `frame` of the microphone `named`, captured at `at`: it goes to the recording under way, and
/// what the stage lets out into one of the game and to the other players.
fn hand_on<T: Transport>(
    worker: &Worker,
    client: &Client<T>,
    stage: &mut dyn CaptureStage,
    (at, frame, named): (Instant, Vec<f32>, Option<&str>),
    how: &Capturing,
    chain: (&mut Encoder, &mut Numbers),
) {
    record_frame(worker, at, &frame, how, named);
    let sink = worker.voice.own_sink(named);
    let said = |taken: Instant, samples: &[f32]| {
        if has_voice(samples) {
            worker.voice.own_voice(at);
        }
        if let Some(sink) = &sink {
            sink.own(taken, samples);
            worker.voice.own_kept(at);
        }
    };
    let peak = level(&frame);
    let packets = step(stage, at, frame, how, chain, &said);
    let went = !packets.is_empty();
    send(worker, client, &packets, at);
    worker.voice.sending(worker.run, peak, went);
}

/// Whether the microphone may be opened (or stay open) for a recording alone: the one the player
/// chose has to be the recording's own, else the recording is lost before anything is opened.
fn may_open(worker: &Worker, open: Option<&Open>, microphones: &mut dyn Microphones) -> bool {
    let chosen = worker.voice.settings().0.input;
    if open.is_some_and(|open| open.chosen == chosen) {
        return true;
    }
    still_there(worker, microphones)
}

/// Whether the recording under way still has its own microphone; when not, it is lost for that.
fn still_there(worker: &Worker, microphones: &mut dyn Microphones) -> bool {
    let named = microphones.named(worker.voice.settings().0.input.as_ref());
    worker.voice.recording_from(named.as_deref()).is_some()
}

/// Hands `frame` of the microphone `named`, scaled by the microphone's volume, to the recording
/// under way, if any.
fn record_frame(worker: &Worker, at: Instant, frame: &[f32], how: &Capturing, named: Option<&str>) {
    if let Some(sink) = worker.voice.recording_from(named) {
        let mut scaled = frame.to_vec();
        crate::stages::scale(&mut scaled, how.microphone_percent);
        sink.frame(at, &scaled);
    }
}

fn fail(worker: &Worker, message: String) {
    if !worker.stopping() {
        worker.voice.capture_failed(worker.run, message);
    }
}

/// The next frame of the microphone, in −1 to 1; it is opened (again) when it is not open or
/// the player chose another since; Windows' default in place of the chosen one if `stand_in`
/// allows it.
fn read(
    worker: &Worker,
    open: &mut Option<Open>,
    stand_in: bool,
    microphones: &mut dyn Microphones,
) -> Result<Vec<f32>, String> {
    let chosen = worker.voice.settings().0.input;
    if open.as_ref().is_some_and(|open| open.chosen != chosen) {
        *open = None;
    }
    let microphone = match open {
        Some(open) => open,
        None => match microphones.open(chosen.as_ref(), stand_in) {
            Ok(device) => open.insert(Open { device, chosen }),
            Err(error) => return Err(format!("The microphone did not open: {error}.")),
        },
    };
    match microphone.device.read() {
        Ok(frame) => Ok(frame
            .iter()
            .map(|sample| f32::from(*sample) / SAMPLE_FULL_SCALE)
            .collect()),
        Err(error) => Err(format!("The microphone stopped: {error}.")),
    }
}

/// One captured frame through the stage: the packets that go out now, oldest first. A frame
/// the stage held back for longer than [`STALE`] is dropped; one that does not encode is lost. `said`
/// hears each frame that goes out.
fn step(
    stage: &mut dyn CaptureStage,
    at: Instant,
    frame: Vec<f32>,
    how: &Capturing,
    (encoder, numbers): (&mut Encoder, &mut Numbers),
    said: &dyn Fn(Instant, &[f32]),
) -> Vec<Packet> {
    let mut packets = Vec::new();
    stage.frame(at, frame, how, &mut |taken, samples| {
        if at.saturating_duration_since(taken) >= STALE {
            return;
        }
        match encoder.encode_float(samples, numbers.next()) {
            Ok(packet) => {
                said(taken, samples);
                packets.push(packet);
            }
            Err(error) => tracing::debug!("voice: a frame did not encode: {error}"),
        }
    });
    packets
}

/// Sends `packets`, captured at `at`: only while the game knows where the player is.
fn send<T: Transport>(worker: &Worker, client: &Client<T>, packets: &[Packet], at: Instant) {
    if packets.is_empty() || worker.voice.fresh_scene(at).is_none() {
        return;
    }
    let counters = worker.voice.counting();
    for packet in packets {
        // A frame that cannot go out is counted, not retried: late speech is worth nothing.
        match client.send(packet) {
            Ok(()) => Counters::add(&counters.sent),
            Err(_) => Counters::add(&counters.send_failed),
        }
    }
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod recording_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FRAME_SAMPLES, codec::Decoder, stages::Plain};

    const KEY: Capturing = Capturing {
        key_held: true,
        open_microphone: false,
        noise_suppression: false,
        microphone_percent: 100,
    };

    /// A stage that holds every frame back once and sends it with the next.
    #[derive(Default)]
    struct Late(Option<(Instant, Vec<f32>)>);

    impl CaptureStage for Late {
        fn frame(
            &mut self,
            at: Instant,
            samples: Vec<f32>,
            _how: &Capturing,
            send: &mut dyn FnMut(Instant, &[f32]),
        ) {
            if let Some((then, held)) = self.0.replace((at, samples.clone())) {
                send(then, &held);
            }
            send(at, &samples);
        }

        fn reset(&mut self) {
            self.0 = None;
        }
    }

    #[test]
    fn a_frame_goes_through_the_stage_and_is_numbered() {
        let mut encoder = Encoder::new().unwrap();
        let mut numbers = Numbers(u32::MAX);
        let at = Instant::now();
        let frame = vec![0.1; FRAME_SAMPLES];
        let packets = step(
            &mut Plain,
            at,
            frame.clone(),
            &KEY,
            (&mut encoder, &mut numbers),
            &|_, _| (),
        );
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].sequence(), u32::MAX);
        let mut decoder = Decoder::new().unwrap();
        assert_eq!(decoder.decode(&packets[0]).unwrap().len(), FRAME_SAMPLES);
        // The number wraps past 0.
        let packets = step(
            &mut Plain,
            at,
            frame.clone(),
            &KEY,
            (&mut encoder, &mut numbers),
            &|_, _| (),
        );
        assert_eq!(packets[0].sequence(), 1);
        // Without the key, the plain stage sends nothing.
        let open = Capturing {
            key_held: false,
            ..KEY
        };
        assert!(
            step(
                &mut Plain,
                at,
                frame,
                &open,
                (&mut encoder, &mut numbers),
                &|_, _| ()
            )
            .is_empty()
        );
    }

    #[test]
    fn a_frame_held_back_too_long_is_dropped() {
        let mut encoder = Encoder::new().unwrap();
        let mut numbers = Numbers(1);
        let mut late = Late::default();
        let start = Instant::now();
        let frame = vec![0.0; FRAME_SAMPLES];
        let first = step(
            &mut late,
            start,
            frame.clone(),
            &KEY,
            (&mut encoder, &mut numbers),
            &|_, _| (),
        );
        assert_eq!(first.len(), 1);
        // Held back for less than STALE: both go, the older first.
        let soon = start + Duration::from_millis(40);
        let both = step(
            &mut late,
            soon,
            frame.clone(),
            &KEY,
            (&mut encoder, &mut numbers),
            &|_, _| (),
        );
        assert_eq!(both.len(), 2);
        assert!(both[0].sequence() < both[1].sequence());
        // Held back for STALE: only the new one goes.
        let later = soon + STALE;
        let one = step(
            &mut late,
            later,
            frame,
            &KEY,
            (&mut encoder, &mut numbers),
            &|_, _| (),
        );
        assert_eq!(one.len(), 1);
    }
}

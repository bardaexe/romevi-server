// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The measured proof that a recording holds the voices of those who allow it and no other's, on the
//! real way: a stand-in for the title plays through Windows, two talkers speak at once through the
//! real voice engine, and a recording is made of it all, whose levels are measured. Run by hand, as it
//! plays quiet tones for a quarter of a minute and writes the recording where it is told:
//!
//! ```text
//! ROMEVI_SCREEN_OUT=<folder> cargo test --release -p romevi-client --lib two_talkers -- --ignored --nocapture
//! ```
//!
//! The microphone is never opened: nobody holds the talk key.

use super::slots::tests::Title;
use super::*;
use crate::capture::screen::encoder;
use crate::capture::screen::tests::stripes;
use crate::pages::capture::sight;
use romevi_session::datagram::voice::{self, Heard, Relayed};
use romevi_session::mp4::{AAC_LC_48000_STEREO, Writer};
use romevi_session::screen::{SOUND_RATE, TIMESCALE, Video};
use romevi_voice::codec::Encoder;
use romevi_voice::engine::{self, Options};
use romevi_voice::stages::Plain;
use romevi_voice::state::Scene;
use romevi_voice::{FRAME_MS, FRAME_SAMPLES};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

/// The tones: the title's in front on the left, and the two talkers'.
const TITLE_HZ: f32 = 440.0;
const ALLOWS_HZ: f32 = 1000.0;
const REFUSES_HZ: f32 = 1700.0;
/// How loud each is: −50 dB.
const LEVEL: f32 = 0.003;
/// The one who allows it stands to the left of the player; the other speaks on a channel.
const ALLOWS: u64 = 1;
const REFUSES: u64 = 2;
/// Seconds each part takes: the second talker refuses, allows it, takes it back.
const PART: u32 = 4;
const PARTS: u32 = 3;
const SIZE: (u32, u32) = (640, 360);

fn sine(hz: f32, sample: usize) -> f32 {
    (sample as f32 * hz / SOUND_RATE as f32 * std::f32::consts::TAU).sin() * LEVEL
}

/// The server: two talkers' frames, each handed on with the mark as it is now.
struct Server {
    talkers: Mutex<(u32, [Encoder; 2])>,
    second_allows: Arc<AtomicBool>,
    started: Instant,
}

impl romevi_voice::client::Transport for Server {
    fn send(&self, _datagram: &[u8]) -> std::io::Result<()> {
        panic!("nobody talks here");
    }

    fn receive(&self, _wait: Duration) -> std::io::Result<Vec<Vec<u8>>> {
        let mut talkers = self.talkers.lock().unwrap_or_else(PoisonError::into_inner);
        let (sequence, encoders) = &mut *talkers;
        let due = self.started + Duration::from_millis(u64::from(FRAME_MS) * u64::from(*sequence));
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        *sequence += 1;
        let near = Heard::Near {
            range: 30.0,
            at: [-3.0, 0.0, 0.0],
        };
        let second = self.second_allows.load(Ordering::Acquire);
        let speakers = [
            (ALLOWS, ALLOWS_HZ, near, true),
            (REFUSES, REFUSES_HZ, Heard::Channel, second),
        ];
        let frames = speakers.iter().zip(encoders).map(|(speaker, encoder)| {
            let (speaker, hz, heard, recordable) = *speaker;
            let first = *sequence as usize * FRAME_SAMPLES;
            let samples: Vec<f32> = (first..first + FRAME_SAMPLES)
                .map(|n| sine(hz, n))
                .collect();
            let packet = encoder.encode_float(&samples, *sequence).unwrap();
            let frame = Relayed {
                speaker,
                heard,
                sequence: *sequence,
                volume: 100,
                effect: romevi_session::voice_effect::NO_EFFECT,
                recordable,
                speech: packet.bytes(),
            };
            voice::relay(&frame).unwrap()
        });
        Ok(frames.collect())
    }
}

/// What goes to the encoder is kept too, to be measured.
struct Kept(Box<dyn SoundEncoder>, Arc<Mutex<Vec<i16>>>);

impl SoundEncoder for Kept {
    fn unit(&mut self, stereo: &[i16]) -> Result<Vec<Vec<u8>>, String> {
        self.1
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(stereo);
        self.0.unit(stereo)
    }

    fn end(&mut self) -> Vec<Vec<u8>> {
        self.0.end()
    }
}

/// How loud `hz` is in `samples`, in dB of full scale (Goertzel's way, under a Hann window).
fn level(samples: &[f32], hz: f32) -> f32 {
    let length = samples.len() as f64;
    let turn = std::f64::consts::TAU;
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (at, sample) in samples.iter().enumerate() {
        let at = at as f64;
        let window = 0.5 - 0.5 * (turn * at / length).cos();
        let angle = turn * f64::from(hz) * at / f64::from(SOUND_RATE);
        real += f64::from(*sample) * window * angle.cos();
        imaginary += f64::from(*sample) * window * angle.sin();
    }
    // The window halves a tone's size, and a tone is half of each direction.
    let size = 4.0 * real.hypot(imaginary) / length;
    (20.0 * size.max(1e-9).log10()) as f32
}

/// The left and the right side of second `second` of `stereo`, without its edges.
fn sides(stereo: &[i16], second: u32) -> [Vec<f32>; 2] {
    let rate = SOUND_RATE as usize;
    let first = second as usize * rate + rate / 10;
    let part = &stereo[first * 2..(first + rate * 8 / 10) * 2];
    [0, 1].map(|side| {
        let samples = part.iter().skip(side).step_by(2);
        samples
            .map(|sample| f32::from(*sample) / f32::from(i16::MAX))
            .collect()
    })
}

/// The title, on a thread of its own as in the game, until `stop`.
fn title(stop: &Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    let stop = Arc::clone(stop);
    std::thread::spawn(move || {
        let _com = Com::start();
        let title = Title::new().expect("an output for spatial sound");
        let mut sample = 0;
        while !stop.load(Ordering::Acquire) {
            sight::polled(true, Instant::now());
            sample += title.pass(|speaker, frame| match speaker {
                0 => sine(TITLE_HZ, sample + frame),
                _ => 0.0,
            });
        }
    })
}

/// Where the player stands, as the game says it every frame: the engine plays nobody without it.
fn stand() {
    crate::voice::VOICE.update_scene(Scene {
        position: [0.0; 3],
        facing: [0.0, 1.0],
        speakers: HashMap::new(),
    });
}

/// The two talkers, heard through the real voice engine; `second_allows` is the second one's answer.
fn talkers(second_allows: &Arc<AtomicBool>) -> engine::Handle {
    let transport = Server {
        talkers: Mutex::new((1, [Encoder::new().unwrap(), Encoder::new().unwrap()])),
        second_allows: Arc::clone(second_allows),
        started: Instant::now(),
    };
    let options = Options {
        transport,
        microphones: romevi_voice::microphone::of_windows(),
        capture: Box::new(Plain),
        playback: Box::new(Plain),
    };
    engine::start(Arc::clone(&crate::voice::VOICE), options).unwrap()
}

/// The recording, made as its thread makes it: the file, and the sound as it went to the encoder.
fn recorded(second_allows: &AtomicBool) -> (Vec<u8>, Vec<i16>) {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let mut sound = start().unwrap();
    sound.keep(|encoder| Box::new(Kept(encoder, Arc::clone(&kept))));
    let video = Video::default();
    let mut encoder = encoder::windows(SIZE.0, SIZE.1, video).unwrap();
    let mut writer = Writer::h264(SIZE.0 as u16, SIZE.1 as u16).with_sound(AAC_LC_48000_STEREO);
    if let Some(header) = encoder.header() {
        writer.learn(&header);
    }
    std::thread::sleep(Duration::from_secs(1));
    let begun = Instant::now();
    sound.begin(begun);
    for number in 0..PART * PARTS * video.fps {
        let due = begun + Duration::from_secs(1) * number / video.fps;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        second_allows.store(number / (PART * video.fps) == 1, Ordering::Release);
        stand();
        sound.pump(Instant::now(), &mut writer).unwrap();
        let at = u64::from(number * video.ticks_per_frame());
        for sample in encoder.frame(&stripes(SIZE, number), at).unwrap() {
            writer.push(sample).unwrap();
        }
        let heard = crate::voice::VOICE.heard_recently(Instant::now());
        assert!(
            number < video.fps || heard.len() == 2,
            "the player hears both throughout, not {heard:?}: {:?}, {:?}",
            crate::voice::VOICE.status(),
            crate::voice::VOICE.counters()
        );
    }
    for sample in encoder.end() {
        writer.push(sample).unwrap();
    }
    let end = u64::from(PART * PARTS) * u64::from(TIMESCALE);
    sound.finish(end, &mut writer).unwrap();
    let file = writer.finish(video.ticks_per_frame()).concat();
    let stereo = kept.lock().unwrap_or_else(PoisonError::into_inner).clone();
    (file, stereo)
}

/// Second `second` of `stereo`, printed and judged; those in which something changes are only printed.
fn judge(stereo: &[i16], second: u32) {
    let part = sides(stereo, second);
    let [title, allows, other] =
        [TITLE_HZ, ALLOWS_HZ, REFUSES_HZ].map(|hz| [level(&part[0], hz), level(&part[1], hz)]);
    println!(
        "{second:>4}  {:>6.1} / {:<6.1}  {:>6.1} / {:<6.1}  {:>6.1} / {:<6.1}",
        title[0], title[1], allows[0], allows[1], other[0], other[1]
    );
    if second.is_multiple_of(PART) || second == PART * PARTS - 1 {
        return;
    }
    let played = 20.0 * LEVEL.log10();
    assert!(
        (title[0] - played).abs() < 1.0,
        "the title as it was played"
    );
    assert!(title[1] < played - 40.0, "and only on its side");
    assert!(allows[0] > played - 12.0, "the one who allows it is heard");
    for other in other {
        if second / PART == 1 {
            assert!(other > played - 12.0, "the second, while they allow it");
        } else {
            let below = allows[0] - other;
            assert!(below > 50.0, "only {below} dB below");
        }
    }
}

#[test]
#[ignore = "plays quiet tones, and writes a file where it is told"]
fn two_talkers_and_only_the_one_who_allows_it_is_in_the_recording() {
    let folder = std::path::PathBuf::from(std::env::var_os("ROMEVI_SCREEN_OUT").unwrap());
    let _alone = alone();
    let _seen = crate::pages::permissions::tests::ALONE
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let stop = Arc::new(AtomicBool::new(false));
    let second_allows = Arc::new(AtomicBool::new(false));
    let title = title(&stop);
    let voices = talkers(&second_allows);
    let (file, stereo) = recorded(&second_allows);
    stop.store(true, Ordering::Release);
    title.join().unwrap();
    drop(voices);
    std::fs::write(folder.join("two-talkers.mp4"), file).unwrap();

    let seconds = stereo.len() as f64 / 2.0 / f64::from(SOUND_RATE);
    println!("{seconds:.3} s of sound; in dB, left / right:");
    println!("second   title {TITLE_HZ}     allows {ALLOWS_HZ}    second {REFUSES_HZ}");
    for second in 0..PART * PARTS {
        judge(&stereo, second);
    }
}

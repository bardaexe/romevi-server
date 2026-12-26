// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether what a page plays reaches a recording of the game: this program starts `romevi-nui.exe` (built
//! with `media`) as the game does, muted, with a page that plays three tones in the three ways a page
//! can: an audio file, Web Audio and a video with sound; and two files more, one at a tenth of its volume and
//! one muted. It takes the pages' sound for a few seconds (`ToHost::Sound`) and prints how loud each tone is
//! in each ring, each second: nothing before, the first three while it is taken, the quiet one 20 dB below its
//! file, the muted one never, and nothing after. After nine seconds the page halves the first file's volume.
//!
//! ```text
//! cargo run -p romevi-nui --example sounds -- <romevi-nui.exe> <tone.ogg> <video.webm> <quiet.ogg> <muted.ogg>
//! ```
use romevi_nui::{
    ipc::{self, FromHost, ToHost},
    launch::{self, Limits, Options, Priority},
    shm::Shared,
    sound::{LANES, Memory, RATE, Reader},
};
use romevi_session::nui::UiIndex;
use std::{
    collections::BTreeMap,
    io::BufReader,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// The tones the page plays: the file's, Web Audio's, the video's, the quiet file's and the muted one's.
const TONES: [f32; 5] = [2500.0, 3100.0, 3900.0, 1300.0, 1900.0];
/// Seconds of each part: before the sound is taken, while it is, and after.
const BEFORE: u64 = 6;
const TAKEN: u64 = 6;
const AFTER: u64 = 3;

const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><body>
<audio src="tone.ogg" autoplay loop></audio>
<video src="video.webm" autoplay loop style="width:320px"></video>
<audio id="quiet" src="quiet.ogg" loop></audio>
<audio id="muted" src="muted.ogg" loop muted></audio>
<script>
const context = new AudioContext();
const tone = context.createOscillator();
const quiet = context.createGain();
tone.frequency.value = 3100;
quiet.gain.value = 0.1;
tone.connect(quiet).connect(context.destination);
tone.start();
const still = document.getElementById('quiet');
still.volume = 0.1;
still.play();
document.getElementById('muted').play();
setTimeout(() => document.querySelector('audio').volume = 0.5, 9000);
const elements = ['audio', 'video'].map(kind => document.querySelector(kind));
const states = () => elements.map(one =>
    (one.error ? 'error ' + one.error.code : one.paused ? 'paused' : 'plays') + ' at ' + one.currentTime.toFixed(1));
setInterval(() => Nui.call('state', states().concat(context.state + ' at ' + context.currentTime.toFixed(1))), 3000);
</script>"#;

/// Answers the host's file reads, and prints what it says.
fn serve(
    hearing: &mpsc::Receiver<FromHost>,
    output: &mut std::fs::File,
    files: &BTreeMap<String, Vec<u8>>,
) {
    while let Ok(message) = hearing.try_recv() {
        match message {
            FromHost::Read { id, path, .. } => {
                let bytes = files.get(&path);
                let size = bytes.map(|bytes| bytes.len() as u64);
                ipc::write(output, &ToHost::File { id, size }).unwrap();
                if let Some(bytes) = bytes {
                    ipc::write_bytes(output, bytes).unwrap();
                }
            }
            FromHost::Log { text } => println!("    host: {text}"),
            FromHost::Hung { resource, .. } => println!("    hung: {resource}"),
            FromHost::Callback { body, .. } => println!("    page: {body}"),
            _ => {}
        }
    }
}

/// How loud `hz` is in `samples`, in dB of full scale (Goertzel's way, under a Hann window).
fn level(samples: &[f32], hz: f32) -> f64 {
    let length = samples.len() as f64;
    let turn = std::f64::consts::TAU;
    let (mut real, mut imaginary) = (0.0, 0.0);
    for (at, sample) in samples.iter().enumerate() {
        let window = 0.5 - 0.5 * (turn * at as f64 / length).cos();
        let angle = turn * f64::from(hz) * at as f64 / RATE as f64;
        real += f64::from(*sample) * window * angle.cos();
        imaginary += f64::from(*sample) * window * angle.sin();
    }
    20.0 * (4.0 * real.hypot(imaginary) / length.max(1.0))
        .max(1e-9)
        .log10()
}

/// What came into each ring in this second.
fn second(readers: &mut [Reader], memory: &Memory, number: u64) {
    let mut any = false;
    for (lane, (reader, ring)) in readers.iter_mut().zip(&memory.lanes().rings).enumerate() {
        let mut left = Vec::new();
        reader.drain(ring, |_, stereo| {
            left.extend(stereo.as_chunks::<2>().0.iter().map(|pair| pair[0]));
        });
        if left.is_empty() {
            continue;
        }
        any = true;
        let levels = TONES.map(|hz| format!("{:>7.1}", level(&left, hz)));
        println!(
            "{number:>3}  ring {lane}: {:>6} frames, {}, {} left out",
            left.len(),
            levels.join("  "),
            ring.dropped()
        );
    }
    if !any {
        println!("{number:>3}  nothing");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [program, tone, video, quiet, muted] = args.as_slice() else {
        eprintln!("usage: sounds <romevi-nui.exe> <tone.ogg> <video.webm> <quiet.ogg> <muted.ogg>");
        std::process::exit(2);
    };
    let read = |path: &String| std::fs::read(path).expect("a file cannot be read");
    let files = BTreeMap::from([
        ("index.html".to_owned(), PAGE.as_bytes().to_vec()),
        ("tone.ogg".to_owned(), read(tone)),
        ("video.webm".to_owned(), read(video)),
        ("quiet.ogg".to_owned(), read(quiet)),
        ("muted.ogg".to_owned(), read(muted)),
    ]);
    let screen = Shared::create().unwrap();
    let options = Options {
        network: false,
        width: 1280,
        height: 720,
        limits: Limits::default(),
        strict_handles: true,
        priority: Priority::AboveNormal,
    };
    let host =
        launch::start(Path::new(program), &screen, &options).expect("the host did not start");
    let mut input = BufReader::new(host.from_host.try_clone().unwrap());
    let mut output = host.to_host.try_clone().unwrap();
    let (heard, hearing) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(Some(message)) = ipc::read::<FromHost>(&mut input) {
            if heard.send(message).is_err() {
                break;
            }
        }
    });
    let index = UiIndex::build_pages(Some("index.html"), &[], &files).unwrap();
    for message in [
        ToHost::Audio {
            volume: 0.0,
            muted: true,
        },
        ToHost::Page {
            resource: "sounds".into(),
            version: "v1".into(),
            server: "ssounds".into(),
            index: serde_json::to_value(&index).unwrap(),
        },
    ] {
        ipc::write(&mut output, &message).unwrap();
    }
    let memory = Memory::create().unwrap();
    let rings = &memory.lanes().rings;
    let mut readers: [Reader; LANES] = std::array::from_fn(|lane| Reader::new(&rings[lane]));
    println!(
        "     in dB: the file's {}, Web Audio's {}, the video's {}, the quiet one's {}, the muted one's {}",
        TONES[0], TONES[1], TONES[2], TONES[3], TONES[4]
    );
    let started = Instant::now();
    for number in 1..=BEFORE + TAKEN + AFTER {
        while started.elapsed() < Duration::from_secs(number) {
            serve(&hearing, &mut output, &files);
            std::thread::sleep(Duration::from_millis(5));
        }
        second(&mut readers, &memory, number);
        let told = if number == BEFORE {
            Some(host.hand(memory.handle()).unwrap())
        } else if number == BEFORE + TAKEN {
            None
        } else {
            continue;
        };
        println!(
            "     {}",
            if told.is_some() {
                "taken from here on"
            } else {
                "not any more"
            }
        );
        ipc::write(&mut output, &ToHost::Sound { memory: told }).unwrap();
    }
    let _ = ipc::write(&mut output, &ToHost::Quit);
    host.wait(Duration::from_secs(3));
}

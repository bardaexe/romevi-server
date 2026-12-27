// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen recording on a PC whose H.264 encoder fails (here on purpose): Motion JPEG, within its
//! bitrate, with the sound beside it.

use super::tests::stripes;
use super::*;
use romevi_session::mp4::{self, AAC_LC_48000_STEREO, Codec, Writer, codec, jpeg_samples};
use romevi_session::screen::{SOUND_RATE, SOUND_UNIT, TIMESCALE};

const SHOWN: (u32, u32) = (1920, 1080);
/// A unit of AAC with nothing to hear in it, on two channels: whole, so that players take the files.
const SILENCE: [u8; 6] = [0x21, 0x10, 0x04, 0x60, 0x8C, 0x1C];

/// What a picture is said to take to encode. An unoptimised build on a slow PC can take over 60 ms, and the
/// budget then rightly leaves pictures out.
const TAKES: Duration = Duration::from_millis(20);

fn fails(_: u32, _: u32, _: Video) -> Result<Box<dyn encoder::VideoEncoder>, String> {
    Err("none, on purpose".to_owned())
}

/// A recording of `seconds` of the pictures `paint` makes for a size and a number, without an H.264
/// encoder: its parts, its size and the pictures in it.
fn recorded(
    video: Video,
    seconds: u32,
    paint: impl Fn((u32, u32), u32) -> Vec<u8>,
) -> (Vec<Vec<u8>>, (u32, u32), u32) {
    let (mut encoder, size) = choice::choose(fails, SHOWN, video);
    assert_eq!(encoder.codec(), Codec::Jpeg);
    let mut writer = Writer::jpeg(size.0 as u16, size.1 as u16).with_sound(AAC_LC_48000_STEREO);
    let mut parts = Vec::new();
    let mut pictures = 0;
    let mut units = 0;
    for number in 0..seconds * video.fps {
        let at = u64::from(number * video.ticks_per_frame());
        while units * u64::from(SOUND_UNIT) * u64::from(TIMESCALE) <= at * u64::from(SOUND_RATE) {
            writer.push_sound(SILENCE.to_vec()).unwrap();
            units += 1;
        }
        if encoder.due(at) {
            for sample in encoder.frame(&paint(size, number), at).unwrap() {
                pictures += 1;
                writer.push(sample).unwrap();
            }
        }
        parts.extend(writer.take());
    }
    parts.extend(writer.finish(video.ticks_per_frame()));
    (parts, size, pictures)
}

#[test]
fn without_an_h264_encoder_a_recording_starts_all_the_same() {
    let upload = Arc::new(Upload::default());
    let recorder = Recorder::with(7, Video::default(), SHOWN, upload, (fails, None)).unwrap();
    let begun = Instant::now();
    while recorder.ready().is_none() {
        assert!(begun.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(recorder.ready(), Some(Ok(None)));
    recorder.finish();
}

#[test]
fn its_parts_are_what_a_server_keeps_within_the_bitrate_and_with_sound() {
    const SECONDS: u32 = 10;
    encoder::SAID_TO_TAKE.set(Some(TAKES));
    for kbps in [200, 800, 1500] {
        let video = Video {
            kbps,
            ..Video::default()
        };
        let (parts, size, pictures) = recorded(video, SECONDS, stripes);
        assert_eq!(codec(&parts[0]), Some(Codec::Jpeg));
        for (at, part) in parts.iter().enumerate() {
            assert!(mp4::part_facts(part, at == 0).is_some(), "part {at}");
            assert!(jpeg_samples(part), "part {at}");
        }
        let file = parts.concat();
        let most = u64::from(kbps) * 1000 / 8 * u64::from(SECONDS + 1);
        assert!(file.len() as u64 <= most, "{kbps}: {} bytes", file.len());
        assert!(pictures >= SECONDS * 3, "{kbps}: {pictures} of {size:?}");
        let end = mp4::file_end(&file).unwrap() as f64 / f64::from(TIMESCALE);
        assert!((end - f64::from(SECONDS)).abs() < 0.5, "{end} s");
    }
}

/// What it makes of real pictures of the game, and files to look at. The pictures are raw frames, four
/// bytes a pixel (red, green, blue, nothing) at 1920 by 1080, one file each, in the order of their names:
/// `ROMEVI_SCREEN_IN=<folder> ROMEVI_SCREEN_OUT=<folder> cargo test --release -p romevi-client --lib
/// what_the_fallback_makes -- --ignored --nocapture`.
#[test]
#[ignore = "reads pictures and writes files where it is told"]
fn what_the_fallback_makes_of_the_game() {
    let folder = |name| std::path::PathBuf::from(std::env::var_os(name).unwrap());
    let mut files: Vec<_> = std::fs::read_dir(folder("ROMEVI_SCREEN_IN"))
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    files.sort();
    let frames: Vec<_> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
    let seconds = frames.len() as u32 / Video::default().fps;
    for (kbps, width) in [(800, 640), (1500, 640), (1500, 1280), (4000, 1280)] {
        let video = Video {
            kbps,
            width,
            ..Video::default()
        };
        let begun = Instant::now();
        let (parts, size, pictures) = recorded(video, seconds, |size, number| {
            let view = screen_grab::View {
                width: SHOWN.0,
                height: SHOWN.1,
                pitch: SHOWN.0 as usize * 4,
                layout: crate::pages::photo::Layout::Rgba8,
                rows: &frames[number as usize],
            };
            convert::nv12(&view, size.0, size.1, convert::Range::Full)
        });
        let file = parts.concat();
        println!(
            "{kbps} kbit/s, {width} asked: {size:?}, {pictures} pictures in {seconds} s, {} bytes a picture, {} kbit/s, {:?} a picture",
            file.len() as u32 / pictures.max(1),
            file.len() as u32 * 8 / 1000 / seconds.max(1),
            begun.elapsed() / pictures.max(1)
        );
        std::fs::write(
            folder("ROMEVI_SCREEN_OUT").join(format!("jpeg-{kbps}-{width}.mp4")),
            file,
        )
        .unwrap();
    }
}

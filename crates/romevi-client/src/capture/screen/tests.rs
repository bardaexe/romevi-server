// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen recording with encoders that fail on purpose, and with this PC's own.

use super::encoder::{Make, VideoEncoder};
use super::*;
use romevi_session::mp4::{Codec, Sample, Writer};
use romevi_session::screen::TIMESCALE;

const SIZE: (u32, u32) = (640, 360);
/// How long a test waits for the recording's thread.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest picture, rate and bitrate a script may ask for.
const LARGEST: Video = Video {
    width: 1280,
    fps: 30,
    kbps: 4000,
};
const LARGEST_SIZE: (u32, u32) = (1280, 720);

fn started(make: Make) -> Recorder {
    with_sound(make, None)
}

fn with_sound(make: Make, sound: Option<sound::Make>) -> Recorder {
    let upload = Arc::new(Upload::default());
    Recorder::with(7, Video::default(), SIZE, upload, (make, sound)).unwrap()
}

/// The recording's answer about its encoder, waited for.
fn answer(recorder: &Recorder) -> Ready {
    let start = Instant::now();
    loop {
        if let Some(answer) = recorder.ready() {
            return answer;
        }
        assert!(start.elapsed() < PATIENCE, "no answer");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// An encoder that takes every picture and gives nothing.
struct Silent;

impl VideoEncoder for Silent {
    fn codec(&self) -> Codec {
        Codec::H264
    }

    fn range(&self) -> convert::Range {
        convert::Range::Video
    }

    fn header(&self) -> Option<Vec<u8>> {
        None
    }

    fn frame(&mut self, _nv12: &[u8], _at: u64) -> Result<Vec<Sample>, String> {
        Ok(Vec::new())
    }

    fn end(&mut self) -> Vec<Sample> {
        Vec::new()
    }
}

/// A recording refused or taken back while its encoder is tried: nothing more is begun for it.
#[test]
fn a_recording_given_up_while_its_encoder_is_tried_goes_no_further() {
    static GIVEN_UP: AtomicBool = AtomicBool::new(false);
    static SOUND_BEGUN: AtomicBool = AtomicBool::new(false);
    let slow: Make = |_, _, _| {
        while !GIVEN_UP.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(Box::new(Silent))
    };
    let recorder = with_sound(
        slow,
        Some(|| {
            SOUND_BEGUN.store(true, Ordering::Release);
            Err("begun".to_owned())
        }),
    );
    assert!(recorder.ready().is_none(), "still tried");
    let shared = Arc::clone(&recorder.shared);
    recorder.finish();
    GIVEN_UP.store(true, Ordering::Release);
    let start = Instant::now();
    while Arc::strong_count(&shared) > 1 {
        assert!(start.elapsed() < PATIENCE, "its thread ends");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!SOUND_BEGUN.load(Ordering::Acquire));
    assert!(open(&shared.ready).is_none());
}

#[test]
fn a_recording_whose_sound_cannot_be_had_starts_and_says_why() {
    let silent = |_, _, _| Ok(Box::new(Silent) as Box<dyn VideoEncoder>);
    let recorder = with_sound(silent, Some(|| Err("no sound encoder".to_owned())));
    assert_eq!(answer(&recorder), Ok(Some("no sound encoder".to_owned())));
    recorder.finish();
    let recorder = started(silent);
    assert_eq!(answer(&recorder), Ok(None), "none was wanted");
    recorder.finish();
}

#[test]
fn an_encoder_that_hangs_is_given_up_without_waiting_for_it() {
    let recorder = started(|_, _, _| {
        std::thread::sleep(Duration::from_secs(2));
        Ok(Box::new(Silent))
    });
    let begun = Instant::now();
    assert_eq!(recorder.ready(), None, "the game goes on meanwhile");
    assert_eq!(recorder.broken(begun), None);
    let later = begun + HANGS + Duration::from_secs(1);
    assert_eq!(recorder.broken(later), Some(End::Failed));
    recorder.finish();
    assert!(
        begun.elapsed() < Duration::from_secs(1),
        "nobody waited for the thread"
    );
}

#[test]
fn an_encoder_that_gives_nothing_ends_the_recording() {
    let job = Job {
        id: 7,
        video: Video::default(),
        shown: SIZE,
        sound: None,
        upload: Arc::new(Upload::default()),
        shared: Arc::new(Shared::new()),
    };
    let mut silent = Silent;
    let mut writer = Writer::h264(640, 360);
    let start = Instant::now();
    let mut heard = start;
    let mut feed = |now| job.feed(&mut silent, &mut writer, (&[], 0), &mut heard, now);
    assert_eq!(feed(start + job::SILENT / 2), Ok(()));
    let (end, why) = feed(start + job::SILENT).unwrap_err();
    assert_eq!(
        (end, why.as_str()),
        (End::Failed, "its encoder gives nothing")
    );
}

/// Moving stripes, as NV12: something to encode.
pub(super) fn stripes((width, height): (u32, u32), number: u32) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut picture = vec![128u8; width * height * 3 / 2];
    for (at, luma) in picture[..width * height].iter_mut().enumerate() {
        let (x, y) = (at % width, at / width);
        *luma = (16 + (x + y / 2 + number as usize * 3) % 200) as u8;
    }
    picture
}

/// A recording made for a test: the file, and what a picture took.
struct Encoded {
    file: Vec<u8>,
    longest: Duration,
    average: Duration,
}

/// `seconds` of moving stripes through this PC's encoder.
fn encoded(size: (u32, u32), video: Video, seconds: u32) -> Result<Encoded, String> {
    let large = |_| "a frame was larger than a part".to_owned();
    let mut encoder = encoder::windows(size.0, size.1, video)?;
    let mut writer = Writer::h264(size.0 as u16, size.1 as u16);
    if let Some(header) = encoder.header() {
        writer.learn(&header);
    }
    let (mut longest, mut all) = (Duration::ZERO, Duration::ZERO);
    let frames = video.fps * seconds;
    for number in 0..frames {
        let picture = stripes(size, number);
        let begun = Instant::now();
        let samples = encoder.frame(&picture, u64::from(number * TIMESCALE / video.fps))?;
        longest = longest.max(begun.elapsed());
        all += begun.elapsed();
        for sample in samples {
            writer.push(sample).map_err(large)?;
        }
    }
    for sample in encoder.end() {
        writer.push(sample).map_err(large)?;
    }
    let parts = writer.finish(video.ticks_per_frame());
    for (at, part) in parts.iter().enumerate() {
        let facts = romevi_session::mp4::part_facts(part, at == 0);
        assert!(facts.is_some(), "part {at} is not what a server keeps");
    }
    Ok(Encoded {
        file: parts.concat(),
        longest,
        average: all / frames,
    })
}

/// Windows' encoder on this PC, for the least, the usual and the most a script may ask for.
/// Without one (a Windows without its media features) there is nothing to check here.
#[test]
fn this_pcs_encoder_makes_a_file_as_long_as_it_ran() {
    let least = Video {
        width: 320,
        fps: 5,
        kbps: 200,
    };
    for (size, video) in [
        (SIZE, Video::default()),
        (LARGEST_SIZE, LARGEST),
        ((320, 180), least),
        ((454, 256), Video::default()),
    ] {
        match encoded(size, video, 3) {
            Ok(made) => {
                let end = romevi_session::mp4::file_end(&made.file).unwrap();
                let seconds = end as f64 / f64::from(TIMESCALE);
                assert!((2.9..3.1).contains(&seconds), "{size:?}: {seconds} s");
            }
            Err(why) => println!("no encoder on this PC: {why}"),
        }
    }
}

/// What a recording costs on this PC, and files to look at: `ROMEVI_SCREEN_OUT=<folder> cargo
/// test --release -p romevi-client --lib what_a_screen_recording_costs -- --ignored --nocapture`.
#[test]
#[ignore = "measures, and writes files where it is told"]
fn what_a_screen_recording_costs() {
    let folder = std::path::PathBuf::from(std::env::var_os("ROMEVI_SCREEN_OUT").unwrap());
    // The step before the encoder: a 2560 by 1440 frame, read and made NV12.
    let (width, height, pitch) = (2560, 1440, 2560 * 4);
    let rows = vec![90u8; pitch * 1440];
    for (size, video) in [(SIZE, Video::default()), (LARGEST_SIZE, LARGEST)] {
        let made = encoded(size, video, 10).unwrap();
        let view = screen_grab::View {
            width,
            height,
            pitch,
            layout: crate::pages::photo::Layout::Bgra8,
            rows: &rows,
        };
        let begun = Instant::now();
        let picture = convert::nv12(&view, size.0, size.1, convert::Range::Video);
        println!(
            "{size:?} at {} a second: NV12 in {:?} ({} bytes), encoded in {:?} (longest {:?}), a file of {} bytes",
            video.fps,
            begun.elapsed(),
            picture.len(),
            made.average,
            made.longest,
            made.file.len()
        );
        std::fs::write(folder.join(format!("screen-{}.mp4", size.0)), made.file).unwrap();
    }
}

#[test]
fn a_recording_without_a_picture_ends_unless_the_player_is_away() {
    let start = Instant::now();
    let mut pictured = start;
    let late = start + job::NO_PICTURE;
    assert!(!job::without_picture(
        &mut pictured,
        late - Duration::from_millis(1),
        true
    ));
    assert!(
        !job::without_picture(&mut pictured, late, false),
        "away: nothing is waited for"
    );
    assert!(
        !job::without_picture(&mut pictured, late, true),
        "back: counted from here"
    );
    assert!(job::without_picture(
        &mut pictured,
        late + job::NO_PICTURE,
        true
    ));
}

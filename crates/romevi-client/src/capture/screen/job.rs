// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen recording's thread ([`super`]): the encoder chosen ([`super::choice`]) and the sound's
//! made and tried, then each frame grabbed read, encoded and written, the sound heard meanwhile
//! beside it, and at the end what the encoders held and the last fragment.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use romevi_session::mp4::{AAC_LC_48000_STEREO, Codec, Sample, TooLarge, Writer};
use romevi_session::record::End;
use romevi_session::screen::{TIMESCALE, Video};

use super::choice;
use super::encoder::{Make, VideoEncoder};
use super::sound::{self, Sound};
use super::{Shared, convert};
use crate::capture::upload::Upload;
use crate::pages::screen_grab;

/// How long the thread waits for a frame before it looks whether it should end.
const IDLE: Duration = Duration::from_millis(200);
/// An encoder fed all this while that gives nothing ends the recording.
pub(super) const SILENT: Duration = Duration::from_secs(3);
/// A recording ends when no picture came for this long although the player is at the game.
pub(super) const NO_PICTURE: Duration = Duration::from_secs(5);
/// Why a recording ends whose parts wait too long.
const SLOW: &str = "its upload could not keep up";
/// Nanoseconds a second.
const NANOS: u128 = 1_000_000_000;

/// What the recording's thread does.
pub(super) struct Job {
    pub(super) id: u64,
    pub(super) video: Video,
    /// The size of the game's picture.
    pub(super) shown: (u32, u32),
    /// What makes its sound, for a recording that is to have some.
    pub(super) sound: Option<sound::Make>,
    pub(super) upload: Arc<Upload>,
    pub(super) shared: Arc<Shared>,
}

impl Job {
    /// The whole recording, on its thread, with the encoder `make` gives.
    ///
    /// The encoders are tried as any thread of the game works, which takes them well under a second: on a busy
    /// PC a thread that yields does not get there in time. From the first picture on it yields. One
    /// given up meanwhile goes no further.
    pub(super) fn run(self, make: Make) {
        let given_up = || self.shared.stop.load(Ordering::Acquire);
        let (mut encoder, size) = choice::choose(make, self.shown, self.video);
        let (Ok(wide), Ok(high)) = (u16::try_from(size.0), u16::try_from(size.1)) else {
            return self
                .shared
                .answer(Err("the picture is too large".to_owned()));
        };
        if given_up() {
            return;
        }
        // Without sound it is recorded all the same, and the server is told why.
        let (mut sound, silent) = match self.sound.map(|make| make()) {
            Some(Ok(sound)) => (Some(sound), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        if given_up() {
            return;
        }
        self.shared.answer(Ok(silent));
        yield_to_the_game();
        let mut writer = match encoder.codec() {
            Codec::H264 => Writer::h264(wide, high),
            Codec::Jpeg => Writer::jpeg(wide, high),
        };
        if sound.is_some() {
            writer = writer.with_sound(AAC_LC_48000_STEREO);
        }
        if let Some(header) = encoder.header() {
            writer.learn(&header);
        }
        let end = self.frames((encoder.as_mut(), size), &mut writer, &mut sound);
        let last = encoder.end();
        let _ = self.write(&mut writer, last);
        if let Some(sound) = sound
            && let Err(why) = sound.finish(end, &mut writer)
        {
            tracing::info!("capture: a recording's sound ended early: {why}");
        }
        self.send(writer.finish(self.video.ticks_per_frame()));
    }

    /// Every frame grabbed, until the recording is stopped or goes wrong: the ticks its last one ends
    /// at.
    fn frames(
        &self,
        (encoder, size): (&mut dyn VideoEncoder, (u32, u32)),
        writer: &mut Writer,
        sound: &mut Option<Sound>,
    ) -> u64 {
        // The recording's time begins with its first frame.
        let mut begun = None;
        let mut end = 0;
        let mut heard = Instant::now();
        let mut pictured = Instant::now();
        while !self.shared.stop.load(Ordering::Acquire) {
            self.shared.alive(Instant::now());
            if !self.hear(writer, sound) {
                self.shared.broke(End::Slow, SLOW);
                break;
            }
            let Some(frame) = screen_grab::take(IDLE) else {
                if let Some(why) = screen_grab::refused() {
                    self.shared.broke(End::Failed, &why);
                    break;
                }
                // No frame: no answer of the encoder's to wait for either.
                let now = Instant::now();
                heard = now;
                if without_picture(&mut pictured, now, screen_grab::frames_must_come(now)) {
                    self.shared
                        .broke(End::Failed, "the game's picture does not come");
                    break;
                }
                continue;
            };
            pictured = Instant::now();
            if let Some(sound) = sound {
                sound.begin(frame.at);
            }
            let at = ticks_since(*begun.get_or_insert(frame.at), frame.at);
            end = at + u64::from(self.video.ticks_per_frame());
            if !encoder.due(at) {
                screen_grab::give_back(frame);
                continue;
            }
            let picture = frame.read(|view| convert::nv12(view, size.0, size.1, encoder.range()));
            screen_grab::give_back(frame);
            let fed = picture
                .map_err(|why| (End::Failed, why))
                .and_then(|picture| {
                    let now = Instant::now();
                    self.feed(encoder, writer, (&picture, at), &mut heard, now)
                });
            if let Err((end, why)) = fed {
                self.shared.broke(end, &why);
                break;
            }
        }
        end
    }

    /// The sound heard since the last time, written and queued: false when it did not fit the upload.
    /// One that goes wrong ends there, and the picture goes on.
    fn hear(&self, writer: &mut Writer, sound: &mut Option<Sound>) -> bool {
        let Some(heard) = sound else {
            return true;
        };
        if let Err(why) = heard.pump(Instant::now(), writer) {
            tracing::info!("capture: a recording has no sound from here on: {why}");
            *sound = None;
        }
        self.send(writer.take())
    }

    /// One picture, shown at `at` ticks: encoded, written and queued. `heard` is when the encoder
    /// last gave something; one that is silent for [`SILENT`] ends the recording.
    pub(super) fn feed(
        &self,
        encoder: &mut dyn VideoEncoder,
        writer: &mut Writer,
        (picture, at): (&[u8], u64),
        heard: &mut Instant,
        now: Instant,
    ) -> Result<(), (End, String)> {
        let samples = encoder
            .frame(picture, at)
            .map_err(|why| (End::Failed, why))?;
        if !samples.is_empty() {
            *heard = now;
        } else if now.saturating_duration_since(*heard) >= SILENT {
            return Err((End::Failed, "its encoder gives nothing".to_owned()));
        }
        self.write(writer, samples)
            .map_err(|_| (End::Failed, "a frame was larger than a part".to_owned()))?;
        if self.send(writer.take()) {
            Ok(())
        } else {
            Err((End::Slow, SLOW.to_owned()))
        }
    }

    fn write(&self, writer: &mut Writer, samples: Vec<Sample>) -> Result<(), TooLarge> {
        samples
            .into_iter()
            .try_for_each(|sample| writer.push(sample))
    }

    /// Queue `parts`: false when they did not fit.
    fn send(&self, parts: Vec<Vec<u8>>) -> bool {
        parts
            .into_iter()
            .all(|part| self.upload.push(self.id, part))
    }
}

/// Whether pictures that `must_come` have not for [`NO_PICTURE`], the last at `pictured`: none is waited for
/// while the player is away.
pub(super) fn without_picture(pictured: &mut Instant, now: Instant, must_come: bool) -> bool {
    if !must_come {
        *pictured = now;
    }
    now.saturating_duration_since(*pictured) >= NO_PICTURE
}

/// Ticks of [`TIMESCALE`] from `begun` to `at`.
fn ticks_since(begun: Instant, at: Instant) -> u64 {
    let nanos = at.saturating_duration_since(begun).as_nanos();
    u64::try_from(nanos * u128::from(TIMESCALE) / NANOS).unwrap_or(u64::MAX)
}

/// This thread works only on what the game leaves of the processor.
fn yield_to_the_game() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };
    // SAFETY: this thread's own handle, which needs no closing.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

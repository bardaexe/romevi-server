// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen recording's thread ([`super`]): the encoder chosen ([`super::choice`]), then each
//! frame grabbed read, encoded and written, and at the end what the encoder held and the last
//! fragment.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use romevi_session::mp4::{Sample, TooLarge, Writer};
use romevi_session::record::End;
use romevi_session::screen::{TIMESCALE, Video};

use super::choice::{self, Chosen};
use super::{Shared, convert};
use crate::capture::upload::Upload;
use crate::pages::screen_grab::{self, Grabbed};

/// How long the thread waits for a frame before it looks whether it should end.
const IDLE: Duration = Duration::from_millis(200);
/// Nanoseconds a second.
const NANOS: u128 = 1_000_000_000;

/// What the recording's thread does.
pub(super) struct Job {
    pub(super) id: u64,
    pub(super) video: Video,
    /// The size of the game's picture.
    pub(super) shown: (u32, u32),
    pub(super) upload: Arc<Upload>,
    pub(super) shared: Arc<Shared>,
}

impl Job {
    pub(super) fn run(self, started: &mpsc::Sender<Result<(), String>>) {
        let mut chosen = match choice::first(self.shown, self.video) {
            Ok(chosen) => chosen,
            Err(why) => {
                let _ = started.send(Err(why));
                return;
            }
        };
        let mut wanted = self.want(&chosen, None);
        let _ = started.send(Ok(()));
        let begun = Instant::now();
        while !self.shared.stop.load(Ordering::Acquire) {
            let Some(frame) = screen_grab::take(IDLE) else {
                if let Some(why) = screen_grab::refused() {
                    return self.shared.broke(End::Failed, &why);
                }
                continue;
            };
            if let Err((end, why)) = self.frame(&mut chosen, frame, begun) {
                self.shared.broke(end, &why);
                break;
            }
            wanted = self.want(&chosen, Some(wanted));
        }
        let last = chosen.encoder.end();
        let _ = self.write(&mut chosen.writer, last);
        let last_ticks = ticks_of(self.interval(&chosen));
        let parts = chosen.writer.finish(last_ticks);
        self.send(parts);
    }

    /// How often `chosen`'s encoder wants a frame.
    fn interval(&self, chosen: &Chosen) -> Duration {
        chosen
            .encoder
            .interval()
            .unwrap_or(Duration::from_secs(1) / self.video.fps.max(1))
    }

    /// Asks the grabs for frames as often as `chosen` wants them, when that is not `asked`
    /// already: what is asked now.
    fn want(&self, chosen: &Chosen, asked: Option<Duration>) -> Duration {
        let every = self.interval(chosen);
        if asked != Some(every) {
            screen_grab::want(Some(every));
        }
        every
    }

    /// One frame grabbed: encoded and written, if the sign showed when it was taken.
    fn frame(
        &self,
        chosen: &mut Chosen,
        frame: Grabbed,
        begun: Instant,
    ) -> Result<(), (End, String)> {
        let seen = crate::pages::capture::sign::seen(frame.at);
        let ((width, height), range) = (chosen.size, chosen.encoder.range());
        let picture = seen.then(|| frame.read(|view| convert::nv12(view, width, height, range)));
        let at = ticks_since(begun, frame.at);
        screen_grab::give_back(frame);
        let Some(picture) = picture else {
            return Ok(());
        };
        let picture = picture.map_err(|why| (End::Failed, why))?;
        let given = chosen.encoder.frame(&picture, at);
        let samples = chosen
            .frames(given, self.shown, self.video)
            .map_err(|why| (End::Failed, why))?;
        self.write(&mut chosen.writer, samples)
            .map_err(|_| (End::Failed, "a frame was larger than a part".to_owned()))?;
        if self.send(chosen.writer.take()) {
            Ok(())
        } else {
            Err((End::Slow, "its upload could not keep up".to_owned()))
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

/// Ticks of [`TIMESCALE`] from `begun` to `at`.
fn ticks_since(begun: Instant, at: Instant) -> u64 {
    let nanos = at.saturating_duration_since(begun).as_nanos();
    u64::try_from(nanos * u128::from(TIMESCALE) / NANOS).unwrap_or(u64::MAX)
}

/// `interval` in ticks of [`TIMESCALE`].
fn ticks_of(interval: Duration) -> u32 {
    u32::try_from(interval.as_nanos() * u128::from(TIMESCALE) / NANOS).unwrap_or(u32::MAX)
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A screen recording's thread ([`super`]): the encoder made, then each frame grabbed read,
//! encoded and written, and at the end what the encoder held and the last fragment.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use romevi_session::mp4::{Sample, TooLarge, Writer};
use romevi_session::record::End;
use romevi_session::screen::{TIMESCALE, Video};

use super::encoder::{self, VideoEncoder};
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
    pub(super) size: (u32, u32),
    pub(super) upload: Arc<Upload>,
    pub(super) shared: Arc<Shared>,
}

impl Job {
    pub(super) fn run(self, started: &mpsc::Sender<Result<(), String>>) {
        let (width, height) = self.size;
        let mut encoder = match encoder::windows(width, height, self.video) {
            Ok(encoder) => encoder,
            Err(why) => {
                let _ = started.send(Err(why));
                return;
            }
        };
        let _ = started.send(Ok(()));
        let sizes = (u16::try_from(width), u16::try_from(height));
        let (Ok(wide), Ok(high)) = sizes else {
            return self.shared.broke(End::Failed, "the picture is too large");
        };
        let mut writer = Writer::new(wide, high);
        if let Some(header) = encoder.header() {
            writer.learn(&header);
        }
        let begun = Instant::now();
        while !self.shared.stop.load(Ordering::Acquire) {
            let Some(frame) = screen_grab::take(IDLE) else {
                if let Some(why) = screen_grab::refused() {
                    return self.shared.broke(End::Failed, &why);
                }
                continue;
            };
            if let Err((end, why)) = self.frame(encoder.as_mut(), &mut writer, frame, begun) {
                self.shared.broke(end, &why);
                break;
            }
        }
        let last = encoder.end();
        let _ = self.write(&mut writer, last);
        let parts = writer.finish(self.video.ticks_per_frame());
        self.send(parts);
    }

    /// One frame grabbed: encoded and written, if the sign showed when it was taken.
    fn frame(
        &self,
        encoder: &mut dyn VideoEncoder,
        writer: &mut Writer,
        frame: Grabbed,
        begun: Instant,
    ) -> Result<(), (End, String)> {
        let seen = crate::pages::capture::sign::seen(frame.at);
        let (width, height) = self.size;
        let picture = seen.then(|| frame.read(|view| convert::nv12(view, width, height)));
        let at = ticks_since(begun, frame.at);
        screen_grab::give_back(frame);
        let Some(picture) = picture else {
            return Ok(());
        };
        let picture = picture.map_err(|why| (End::Failed, why))?;
        let samples = encoder
            .frame(&picture, at)
            .map_err(|why| (End::Failed, why))?;
        self.write(writer, samples)
            .map_err(|_| (End::Failed, "a frame was larger than a part".to_owned()))?;
        if self.send(writer.take()) {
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

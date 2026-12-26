// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording of the player's microphone: the voice's capture worker hands it every frame
//! (`romevi_voice::stages::RecordSink`); a frame is written only while the
//! player is at the game (`crate::pages::capture::sight`), as an Ogg Opus clip
//! (`romevi_voice::clip`) whose whole pages go to the upload as they fill.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use romevi_session::record::End;
use romevi_voice::clip::ClipWriter;
use romevi_voice::microphone::Lost;
use romevi_voice::stages::RecordSink;

use super::upload::Upload;

/// One recording of the microphone under way.
pub(crate) struct Clip {
    id: u64,
    writer: Mutex<Option<ClipWriter>>,
    upload: Arc<Upload>,
    /// How it went wrong, if it did: the microphone is gone or failed, a frame did not encode, or a
    /// page did not fit the upload.
    broken: Mutex<Option<End>>,
    /// Whether the player has to be at the game (false in the tests, which have none).
    needs_sight: bool,
}

impl Clip {
    /// Recording `id`, its first pages queued; none when the clip cannot be made or queued.
    pub(crate) fn start(id: u64, upload: Arc<Upload>) -> Option<Arc<Self>> {
        Self::made(id, upload, true)
    }

    fn made(id: u64, upload: Arc<Upload>, needs_sight: bool) -> Option<Arc<Self>> {
        let mut writer = ClipWriter::new().ok()?;
        if !upload.push(id, writer.take()) {
            return None;
        }
        Some(Arc::new(Self {
            id,
            writer: Mutex::new(Some(writer)),
            upload,
            broken: Mutex::new(None),
            needs_sight,
        }))
    }

    /// How it went wrong, if it did.
    pub(crate) fn broken(&self) -> Option<End> {
        *self.broken.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// It went wrong: the first reason counts.
    fn broke(&self, end: End) {
        self.broken
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(end);
    }

    /// The recording ends: its last pages are queued.
    pub(crate) fn finish(&self) {
        let writer = self
            .writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(Ok(last)) = writer.map(ClipWriter::finish) {
            self.upload.push(self.id, last);
        }
    }
}

impl RecordSink for Clip {
    fn listens(&self, now: Instant) -> bool {
        !self.needs_sight || crate::pages::capture::sight::at_the_game(now)
    }

    fn lost(&self, why: Lost) {
        self.broke(match why {
            Lost::Microphone => End::Microphone,
            Lost::Failed => End::Failed,
        });
    }

    fn frame(&self, at: Instant, samples: &[f32]) {
        if self.needs_sight && !crate::pages::capture::sight::at_the_game(at) {
            return;
        }
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(writer) = writer.as_mut() else {
            return;
        };
        if writer.frame(samples).is_err() || !self.upload.push(self.id, writer.take()) {
            self.broke(End::Failed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clips_pages_go_to_the_upload_and_its_end_last() {
        let upload = Arc::new(Upload::default());
        let clip = Clip::made(3, Arc::clone(&upload), false).unwrap();
        let tone = vec![0.2; romevi_voice::FRAME_SAMPLES];
        for _ in 0..50 {
            clip.frame(Instant::now(), &tone);
        }
        assert_eq!(clip.broken(), None);
        clip.finish();
        clip.frame(Instant::now(), &tone);
        assert_eq!(upload.broken(3), None);
        clip.lost(Lost::Microphone);
        clip.lost(Lost::Failed);
        assert_eq!(clip.broken(), Some(End::Microphone), "the first counts");
    }
}

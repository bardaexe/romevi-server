// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording of the player's microphone: the voice's capture worker hands it every frame
//! (`romevi_voice::stages::RecordSink`); a frame is written only while the captures' sign was
//! drawn lately (`crate::pages::capture::sign::seen`), as an Ogg Opus clip
//! (`romevi_voice::clip`) whose whole pages go to the upload as they fill.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use romevi_voice::clip::ClipWriter;
use romevi_voice::stages::RecordSink;

use super::upload::Upload;

/// One recording of the microphone under way.
pub(crate) struct Clip {
    id: u64,
    writer: Mutex<Option<ClipWriter>>,
    upload: Arc<Upload>,
    /// A frame did not encode, or a page did not fit the upload.
    failed: AtomicBool,
    /// Whether the sign may be asked (false in the tests, which have no picture).
    needs_sign: bool,
}

impl Clip {
    /// Recording `id`, its first pages queued; none when the clip cannot be made or queued.
    pub(crate) fn start(id: u64, upload: Arc<Upload>) -> Option<Arc<Self>> {
        Self::made(id, upload, true)
    }

    fn made(id: u64, upload: Arc<Upload>, needs_sign: bool) -> Option<Arc<Self>> {
        let mut writer = ClipWriter::new().ok()?;
        if !upload.push(id, writer.take()) {
            return None;
        }
        Some(Arc::new(Self {
            id,
            writer: Mutex::new(Some(writer)),
            upload,
            failed: AtomicBool::new(false),
            needs_sign,
        }))
    }

    /// Whether a frame or a page went wrong.
    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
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
    fn frame(&self, at: Instant, samples: &[f32]) {
        if self.needs_sign && !crate::pages::capture::sign::seen(at) {
            return;
        }
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(writer) = writer.as_mut() else {
            return;
        };
        if writer.frame(samples).is_err() || !self.upload.push(self.id, writer.take()) {
            self.failed.store(true, Ordering::Release);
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
        assert!(!clip.failed());
        clip.finish();
        clip.frame(Instant::now(), &tone);
        assert_eq!(upload.broken(3), None);
    }
}

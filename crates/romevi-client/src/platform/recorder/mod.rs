// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The flight recorder: the last 90 seconds of where this game put the copies of other players
//! (stand-ins) and of vehicles, against where the session's playback wanted them, and what each
//! was told. It is written as a file in the framework's log folder when the game leaves the
//! server, a few seconds after a copy snapped (at most once a minute), and when the server asks
//! (`flightrecord` on its console). `framework.log` says where each file went.
//!
//! The memory is bounded ([`ring`]: a ring of fixed size per copy, a fixed number of copies);
//! the frame records into it, and files are written off the frame's thread except at the end.

mod file;
mod ring;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ring::Recorder;
pub(crate) use ring::{Reason, Sample, Track};

/// Every copy's samples.
static RECORDER: Mutex<Recorder> = Mutex::new(Recorder::new());

/// Whether a sample of `track` is due at `now` (callers that must read the game for one ask
/// first).
pub(crate) fn due(track: Track, now: Instant) -> bool {
    RECORDER
        .lock()
        .is_ok_and(|recorder| recorder.due(track, now))
}

/// Keep `sample` of `track` when one is due (a snap always); a file a snap asked for is written
/// once it is due, off this thread.
pub(crate) fn record(track: Track, sample: Sample) {
    let write = {
        let Ok(mut recorder) = RECORDER.lock() else {
            return;
        };
        recorder.record(track, sample);
        recorder.take_snap_write(sample.at)
    };
    if write {
        write_in_background(Reason::Snap);
    }
}

/// Write the file on a thread of its own.
pub(crate) fn write_in_background(reason: Reason) {
    let spawned = std::thread::Builder::new()
        .name("romevi-recorder".into())
        .spawn(move || write_now(reason));
    if let Err(error) = spawned {
        tracing::warn!("the flight recorder could not be written: {error}");
    }
}

/// Write the file now, on this thread: the samples taken under the lock, then the file written
/// outside it, and a line in `framework.log`. Nothing to write is no file, unless asked.
pub(crate) fn write_now(reason: Reason) {
    let now = Instant::now();
    let (rows, tracks) = match RECORDER.lock() {
        Ok(recorder) => (recorder.rows(now), recorder.tracks()),
        Err(_) => return,
    };
    if rows.is_empty() && reason != Reason::Asked {
        return;
    }
    let Some(folder) = crate::platform::settings::home() else {
        tracing::warn!("the flight recorder has no folder to go to (no ROME VI home folder)");
        return;
    };
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let text = file::text(&rows, now);
    match file::write(&folder, &file::name(unix, reason), &text) {
        Ok(path) => tracing::info!(
            "flight recorder written ({}): {} ({tracks} copies, {} samples)",
            reason.word(),
            path.display(),
            rows.len()
        ),
        Err(error) => tracing::warn!("the flight recorder could not be written: {error}"),
    }
}

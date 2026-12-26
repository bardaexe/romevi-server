// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A seat's capture stream (`CAPTURE <version>`, `romevi_session::record`): the parts of the
//! recordings the server ordered from that game, one after another, written to their files
//! (`resources::recordings`). A part is read only as fast as the seat's recordings under way may
//! come together (a voice recording's fixed rate, a screen recording's bitrate with room,
//! `world::recordings::read_rate`; QUIC holds the game back meanwhile); a part of a recording the server did not order from this
//! seat is dropped, and one that is not what the kind writes ends its recording.

use crate::{
    app::{Hub, Requester},
    net::{
        connection::{Link, refusal},
        files::FilesOpen,
    },
    resources::service::{AssetPace, RecordingKept, lock_recordings},
};
use romevi_session::mp4::Codec;
use romevi_session::record::{OPENED, is_hello, parse_part};
use romevi_session::{Duplex, Error, Wire};
use std::{sync::atomic::Ordering, time::Instant};

impl Hub {
    /// `CAPTURE <version>`: the capture stream of the seat its connection holds, one a
    /// connection at a time, sent after every other stream.
    pub(crate) fn serve_capture<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        match is_hello(hello) {
            Ok(true) => {}
            Ok(false) | Err(Error::BadFrame) => return wire.write("ERROR bad-frame"),
            Err(error) => return wire.write(&refusal(&error)),
        }
        let Some((id, connection)) = link.seat() else {
            return wire.write("ERROR key");
        };
        let asking = Requester { id, connection };
        if let Err(error) = self.acts_for(&asking) {
            return wire.write(&refusal(&error));
        }
        let Some(recordings) = self.recordings.get() else {
            return wire.write("ERROR resource");
        };
        if link.capture.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let _open = FilesOpen(&link.capture);
        wire.set_priority(romevi_session::record::PRIORITY);
        wire.write(OPENED)?;
        let mut pace = AssetPace::default();
        let player = id.get();
        loop {
            let (recording, length) = parse_part(&wire.read_next()?)?;
            let bytes = wire.read_bytes(length)?;
            let (kept, rate) = {
                let mut table = lock_recordings(recordings);
                let kept = table.part(player, recording, &bytes, Instant::now());
                (kept, table.rate_of(player))
            };
            match kept {
                RecordingKept::Ended => log_ended(player, recording),
                RecordingKept::First(Codec::Jpeg) => log_jpeg(player, recording),
                _ => {}
            }
            pace.set_rate(rate);
            // Read the next part only once this one's share of the rate has passed.
            let wait = pace.take(length as u64, Instant::now());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
    }
}

/// Says in the log that a recording ended for a part it could not keep.
fn log_ended(player: u64, recording: u64) {
    crate::info!(
        "recordings",
        "recording {recording} of player {player} ended: a part could not be kept"
    );
}

/// Says in the log that a screen recording is Motion JPEG (its first part named it).
fn log_jpeg(player: u64, recording: u64) {
    crate::info!(
        "recordings",
        "recording {recording} of player {player} is Motion JPEG: their PC has no H.264 encoder"
    );
}

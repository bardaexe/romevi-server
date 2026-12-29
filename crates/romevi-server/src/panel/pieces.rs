// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Files that go to the browser in pieces, each the answer to an order of its own, so the portal
//! never holds more than one piece and stores none: backups, and the profiler's recordings.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::json;

use super::order::{Outcome, Refusal};

/// The bytes of one piece.
pub(crate) const PIECE: u64 = 512 * 1024;
/// The folder of the profiler's recordings (`resources::profiling` writes them), and how their
/// names end.
pub(crate) const RECORDINGS: &str = "profiles";
const RECORDING_ENDING: &str = ".speedscope.json";

/// The piece of the file at `path` from byte `at`.
pub(crate) fn piece(path: &Path, at: u64) -> Outcome {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = Vec::new();
    file.take(PIECE).read_to_end(&mut bytes)?;
    Ok(json!({ "data": BASE64.encode(&bytes), "bytes": bytes.len(), "size": size }))
}

/// The piece of the recording `name` in the server's folder `root` from byte `at`. Only the
/// profiler's own names, a date and a time, reach a file.
pub(super) fn recording(root: &Path, name: &str, at: u64) -> Outcome {
    let is_one = name.strip_suffix(RECORDING_ENDING).is_some_and(|stamp| {
        let is_plain = |byte: u8| byte.is_ascii_digit() || byte == b'-';
        !stamp.is_empty() && stamp.bytes().all(is_plain)
    });
    let path = root.join(RECORDINGS).join(name);
    if !is_one || !path.is_file() {
        return Err(Refusal::missing("there is no such recording"));
    }
    piece(&path, at)
}

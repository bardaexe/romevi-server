// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The flight recorder's file: CSV, a line a sample, in the framework's log folder (beside
//! `framework.log`), named `flight-recorder-<unix seconds>-<reason>.csv`. The newest
//! [`MAX_FILES`] are kept.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use super::ring::{Reason, Sample, Track};

/// What every file's name starts with.
pub(crate) const PREFIX: &str = "flight-recorder-";
/// What every file's name ends with.
const SUFFIX: &str = ".csv";
/// The most files kept in the folder; older ones are removed.
pub(crate) const MAX_FILES: usize = 10;

/// The file's first line: the columns.
pub(crate) const HEADER: &str = "seconds,track,id,wanted_x,wanted_y,wanted_z,wanted_heading,\
                                 actual_x,actual_y,actual_z,gap,told,snapped,\
                                 actual_heading,sample_age_ms";

/// The file's text: the columns, then each sample of `rows` as a line, its time in seconds
/// before `now` (0 the moment of writing, the oldest about -90).
pub(crate) fn text(rows: &[(Track, Sample)], now: Instant) -> String {
    let mut out = String::with_capacity((rows.len() + 1) * LINE_GUESS);
    out.push_str(HEADER);
    out.push('\n');
    for (track, sample) in rows {
        let seconds = -now.saturating_duration_since(sample.at).as_secs_f32();
        let [wx, wy, wz] = sample.wanted;
        let (actual, gap) = match sample.actual {
            Some(at) => (
                format!("{:.2},{:.2},{:.2}", at[0], at[1], at[2]),
                format!("{:.2}", distance(at, sample.wanted)),
            ),
            None => (",,".to_owned(), String::new()),
        };
        out.push_str(&format!(
            "{seconds:.2},{},{},{wx:.2},{wy:.2},{wz:.2},{:.1},{actual},{gap},{},{},{},{}\n",
            track.kind(),
            track.id(),
            sample.heading,
            sample.told,
            u8::from(sample.snapped),
            sample
                .facing
                .map(|facing| format!("{facing:.1}"))
                .unwrap_or_default(),
            sample
                .age
                .map(|age| format!("{age:.0}"))
                .unwrap_or_default(),
        ));
    }
    out
}

/// About how long a line is, to size the text once.
const LINE_GUESS: usize = 96;

/// The file's name for a write at `unix_seconds` for `reason`.
pub(crate) fn name(unix_seconds: u64, reason: Reason) -> String {
    format!("{PREFIX}{unix_seconds}-{}{SUFFIX}", reason.word())
}

/// Write `text` as `name` in `folder` (made if missing), then remove the oldest recorder
/// files past [`MAX_FILES`]. The file's path.
pub(crate) fn write(folder: &Path, name: &str, text: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = folder.join(name);
    std::fs::write(&path, text)?;
    let mut ours: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_ours(path))
        .collect();
    // The names carry the time: sorted by name is sorted by age.
    ours.sort();
    let surplus = ours.len().saturating_sub(MAX_FILES);
    for old in ours.into_iter().take(surplus) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

/// Whether `path` is a recorder file.
fn is_ours(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

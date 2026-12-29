// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The folder recordings are kept in: one file each, named by its time, only the newest kept.

use super::{ResourceRecording, write_speedscope};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

/// How a recording's file ends: speedscope's own ending.
const ENDING: &str = ".speedscope.json";
/// What a file's name ends with while it is written.
const PART: &str = ".part";
/// The most files kept in a folder; the oldest go when a new one is written.
const KEPT: usize = 20;

/// Writes `recordings` into `folder` as `<time>.speedscope.json` and lets the oldest files go: the
/// new file's name. `time` is digits and dashes, a later time sorting after an earlier one.
pub fn write(folder: &Path, time: &str, recordings: &[ResourceRecording]) -> io::Result<String> {
    fs::create_dir_all(folder)?;
    let name = free(folder, time);
    // Under another name until it is whole: half a file is no recording.
    let part = folder.join(format!("{name}{PART}"));
    let written =
        whole(&part, &name, recordings).and_then(|()| fs::rename(&part, folder.join(&name)));
    if let Err(error) = written {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    for old in extra(names(folder)?) {
        fs::remove_file(folder.join(old))?;
    }
    Ok(name)
}

/// The name for a recording of `time`: numbered when that second has one.
fn free(folder: &Path, time: &str) -> String {
    let first = format!("{time}{ENDING}");
    let others = (2..).map(|number| format!("{time}-{number}{ENDING}"));
    std::iter::once(first.clone())
        .chain(others)
        .find(|name| !folder.join(name).exists())
        .unwrap_or(first)
}

fn whole(path: &Path, name: &str, recordings: &[ResourceRecording]) -> io::Result<()> {
    let mut out = io::BufWriter::new(fs::File::create(path)?);
    write_speedscope(recordings, name, &mut out)?;
    out.flush()
}

/// The names of the recordings in `folder`; anything else in it is left alone.
fn names(folder: &Path) -> io::Result<Vec<String>> {
    let entries = fs::read_dir(folder)?.collect::<io::Result<Vec<_>>>()?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| ours(name))
        .collect())
}

/// Whether `name` is one [`write`] gave.
fn ours(name: &str) -> bool {
    name.strip_suffix(ENDING).is_some_and(|time| {
        !time.is_empty()
            && time
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'-')
    })
}

/// The oldest of `names` past the [`KEPT`] newest: they are named by their time.
fn extra(mut names: Vec<String>) -> Vec<String> {
    names.sort_unstable();
    names.truncate(names.len().saturating_sub(KEPT));
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_of_one_second_are_both_kept_and_no_part_stays() {
        let folder = std::env::temp_dir().join(format!("romevi-files-{}", std::process::id()));
        assert_eq!(write(&folder, "7", &[]).unwrap(), "7.speedscope.json");
        assert_eq!(write(&folder, "7", &[]).unwrap(), "7-2.speedscope.json");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_the_oldest_recordings_of_ours_go() {
        assert!(ours("20261229-101500.speedscope.json"));
        for other in [
            "notes.txt",
            ".speedscope.json",
            "before-the-fix.speedscope.json",
            "20261229-101500.json",
        ] {
            assert!(!ours(other), "{other}");
        }
        let names: Vec<String> = (10..12 + KEPT)
            .rev()
            .map(|n| format!("20261229-1015{n}{ENDING}"))
            .collect();
        assert_eq!(
            extra(names),
            [
                "20261229-101510.speedscope.json",
                "20261229-101511.speedscope.json"
            ]
        );
        assert!(extra(vec!["20261229-101500.speedscope.json".into()]).is_empty());
    }
}

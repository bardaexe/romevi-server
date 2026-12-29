// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The log in files: `logs/<day>.log` in the server's folder, written behind the lines, kept for
//! [`KEPT_DAYS`] days and [`KEPT_BYTES`] bytes at most. The portal's page reads its console and
//! searches from them, also after a crash, when only the keeper answers.
//!
//! ```text
//! 2026-12-29 14:02:40  info   player    Ana joined
//! ```
//! A message's further lines begin with a tab.
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, sync_channel},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::config::private;
use crate::log::{Copied, Level, copy_to};

/// The folder of the files.
const FOLDER: &str = "logs";
const ENDING: &str = ".log";
/// The most of one file; the day goes on in the next.
const FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The most of all files, and how long one is kept.
const KEPT_BYTES: u64 = 128 * 1024 * 1024;
const KEPT_DAYS: i64 = 30;
/// The most lines that wait for a slow disk; more are left out.
const MOST_WAITING: usize = 4096;
/// The most lines one answer carries, and the most bytes read for it.
const MOST_LINES: usize = 400;
const MOST_READ: u64 = 256 * 1024;
/// How often a reader that waits looks for new lines.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The width of the day and time that begin a line.
const STAMP: usize = "2026-12-29 14:02:40".len();
const DAY: usize = "2026-12-29".len();

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Line {
    /// By the server's clock: `2026-12-29 14:02:40`.
    pub(crate) at: String,
    pub(crate) level: String,
    pub(crate) topic: String,
    pub(crate) message: String,
}

/// Lines, and where the next ones begin.
#[derive(Debug, Default, Serialize)]
pub(crate) struct Batch {
    pub(crate) lines: Vec<Line>,
    /// Given back to read on.
    pub(crate) cursor: String,
}

/// What is looked for.
#[derive(Debug, Default)]
pub(crate) struct Search {
    /// In the message, in any case; empty: everything.
    pub(crate) text: String,
    /// The least grave level shown.
    pub(crate) level: Option<Level>,
    pub(crate) topic: Option<String>,
    /// Only this day (`2026-12-29`).
    pub(crate) day: Option<String>,
    /// Only today and this many days before it: a look at the newest lines reads no whole month.
    pub(crate) days: Option<u32>,
    /// The most lines, when fewer than [`MOST_LINES`] are wanted.
    pub(crate) most: Option<usize>,
}

/// Keeps every line of this process in files of the server's folder `root` from now on.
pub fn keep(root: &Path) -> std::io::Result<()> {
    let folder = root.join(FOLDER);
    private::folder(&folder)?;
    let (send, lines) = sync_channel(MOST_WAITING);
    thread::Builder::new()
        .name("romevi-log-files".into())
        .spawn(move || write_all(&folder, &lines))?;
    copy_to(send);
    Ok(())
}

fn write_all(folder: &Path, lines: &Receiver<Copied>) {
    let mut open: Option<(String, File)> = None;
    for line in lines {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let day = &now[..DAY];
        let full = |file: &File| file.metadata().is_ok_and(|about| about.len() >= FILE_BYTES);
        if !open
            .as_ref()
            .is_some_and(|(of, file)| of == day && !full(file))
        {
            open = open_for(folder, day).map(|file| (day.to_owned(), file));
            clear_old(folder);
        }
        if let Some((_, file)) = &mut open {
            // One write for each line: the keeper may add to the same file.
            let _ = file.write_all(written(&now, &line).as_bytes());
        }
    }
}

fn written(now: &str, line: &Copied) -> String {
    let message = line.message.trim_end().replace('\n', "\n\t");
    format!(
        "{now}  {:<5}  {:<8}  {message}\n",
        line.level.name(),
        line.topic
    )
}

/// The file `day`'s lines go to: the first of the day with room.
fn open_for(folder: &Path, day: &str) -> Option<File> {
    let last = files(folder).into_iter().rev().find(|file| file.day == day);
    let (number, bytes) = last.map_or((0, 0), |file| (file.number, file.bytes));
    let number = if bytes >= FILE_BYTES {
        number + 1
    } else {
        number
    };
    let path = folder.join(name_of(day, number));
    private::options().create(true).append(true).open(path).ok()
}

fn name_of(day: &str, number: u32) -> String {
    match number {
        0 => format!("{day}{ENDING}"),
        _ => format!("{day}.{number}{ENDING}"),
    }
}

/// One file of the log.
struct LogFile {
    day: String,
    /// Its place among the day's.
    number: u32,
    bytes: u64,
    path: PathBuf,
}

impl LogFile {
    fn name(&self) -> String {
        name_of(&self.day, self.number)
    }
}

/// The files of the log, oldest first.
fn files(folder: &Path) -> Vec<LogFile> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<LogFile> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.strip_suffix(ENDING)?.to_owned();
            let (day, number) = match name.split_once('.') {
                Some((day, number)) => (day, number.parse().ok()?),
                None => (name.as_str(), 0),
            };
            is_day(day).then(|| LogFile {
                day: day.to_owned(),
                number,
                bytes: entry.metadata().map_or(0, |about| about.len()),
                path: entry.path(),
            })
        })
        .collect();
    found.sort_by(|one, other| (&one.day, one.number).cmp(&(&other.day, other.number)));
    found
}

fn is_day(text: &str) -> bool {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

/// The day `days` before today.
fn day_before(days: i64) -> String {
    let today = chrono::Local::now().date_naive();
    let day = chrono::TimeDelta::try_days(days).and_then(|days| today.checked_sub_signed(days));
    day.unwrap_or(chrono::NaiveDate::MIN)
        .format("%Y-%m-%d")
        .to_string()
}

/// Removes what is too old or too much; never the newest file.
fn clear_old(folder: &Path) {
    let oldest = day_before(KEPT_DAYS);
    let mut held = 0;
    for (age, file) in files(folder).into_iter().rev().enumerate() {
        held += file.bytes;
        if age > 0 && (file.day < oldest || held > KEPT_BYTES) {
            let _ = fs::remove_file(file.path);
        }
    }
}

/// The lines after `cursor`, waiting up to `wait` for one; without a cursor the newest ones.
pub(crate) fn follow(root: &Path, cursor: Option<&str>, wait: Duration) -> Batch {
    let folder = root.join(FOLDER);
    let until = Instant::now() + wait;
    loop {
        let batch = read_from(&folder, cursor);
        if !batch.lines.is_empty() || cursor.is_none() || Instant::now() >= until {
            return batch;
        }
        thread::sleep(LOOK_EVERY);
    }
}

/// What `cursor` (`<file> <byte>`) points at and after it.
fn read_from(folder: &Path, cursor: Option<&str>) -> Batch {
    let files = files(folder);
    let Some(newest) = files.last() else {
        return Batch::default();
    };
    let place = cursor.and_then(|cursor| {
        let (name, at) = cursor.split_once(' ')?;
        let index = files.iter().position(|file| file.name() == name)?;
        Some((index, at.parse::<u64>().ok()?))
    });
    let Some((mut index, mut at)) = place else {
        // The newest lines: the end of the newest file.
        let from = newest.bytes.saturating_sub(MOST_READ);
        let (mut lines, end) = read_part(&newest.path, from);
        if from > 0 && !lines.is_empty() {
            // It begins in the middle of a line.
            lines.remove(0);
        }
        let skipped = lines.len().saturating_sub(MOST_LINES);
        return Batch {
            lines: lines.split_off(skipped),
            cursor: format!("{} {end}", newest.name()),
        };
    };
    if at >= files[index].bytes && index + 1 < files.len() {
        (index, at) = (index + 1, 0);
    }
    let (lines, end) = read_part(&files[index].path, at);
    Batch {
        lines,
        cursor: format!("{} {end}", files[index].name()),
    }
}

/// The whole lines of the file at `path` from byte `from`, and where they end.
fn read_part(path: &Path, from: u64) -> (Vec<Line>, u64) {
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|mut file| {
        file.seek(SeekFrom::Start(from))?;
        file.take(MOST_READ).read_to_end(&mut bytes)
    });
    let whole = match read {
        Ok(_) => bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |at| at + 1),
        Err(_) => 0,
    };
    // A message longer than one part: passed over, or it would be read again for ever.
    let whole = if whole == 0 && bytes.len() as u64 == MOST_READ {
        bytes.len()
    } else {
        whole
    };
    let text = String::from_utf8_lossy(&bytes[..whole]);
    (parse(&text), from + whole as u64)
}

/// The lines in `text`.
fn parse(text: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for written in text.lines() {
        if let Some(more) = written.strip_prefix('\t') {
            if let Some(last) = lines.last_mut() {
                last.message.push('\n');
                last.message.push_str(more);
            }
            continue;
        }
        let Some((at, rest)) = written.split_at_checked(STAMP) else {
            continue;
        };
        let rest = rest.trim_start();
        let (level, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let rest = rest.trim_start();
        let (topic, message) = rest.split_once(' ').unwrap_or((rest, ""));
        lines.push(Line {
            at: at.to_owned(),
            level: level.to_owned(),
            topic: topic.to_owned(),
            message: message.trim_start().to_owned(),
        });
    }
    lines
}

/// The newest lines that `wanted` describes, newest first, and whether there are more.
pub(crate) fn search(root: &Path, wanted: &Search) -> (Vec<Line>, bool) {
    let text = wanted.text.to_lowercase();
    let fits = |line: &Line| {
        let level = Level::parse(&line.level).unwrap_or(Level::Info);
        wanted.level.is_none_or(|least| level <= least)
            && wanted
                .topic
                .as_ref()
                .is_none_or(|topic| *topic == line.topic)
            && (text.is_empty() || line.message.to_lowercase().contains(&text))
    };
    let most = wanted.most.unwrap_or(MOST_LINES).min(MOST_LINES);
    let oldest = wanted.days.map(|days| day_before(days.into()));
    let mut found = Vec::new();
    for file in files(&root.join(FOLDER)).into_iter().rev() {
        if oldest.as_ref().is_some_and(|oldest| file.day < *oldest) {
            break;
        }
        if wanted.day.as_ref().is_some_and(|day| *day != file.day) {
            continue;
        }
        let bytes = fs::read(&file.path).unwrap_or_default();
        let lines = parse(&String::from_utf8_lossy(&bytes));
        for line in lines.into_iter().rev().filter(|line| fits(line)) {
            if found.len() == most {
                return (found, true);
            }
            found.push(line);
        }
    }
    (found, false)
}

/// The days there are lines of, newest first.
pub(crate) fn days(root: &Path) -> Vec<String> {
    let mut days: Vec<String> = files(&root.join(FOLDER))
        .into_iter()
        .rev()
        .map(|file| file.day)
        .collect();
    days.dedup();
    days
}

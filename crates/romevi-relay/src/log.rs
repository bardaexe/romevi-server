// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relay's log: one line each to standard error, with the time (UTC) and the level. The
//! secret is never written here.

use std::{
    sync::atomic::{AtomicU8, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// How much the log shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Only what stops the relay or a link.
    Error,
    /// And what the owner should look at.
    Warn,
    /// And links coming and going (the default).
    Info,
    /// And every refusal as it happens.
    Debug,
}

/// The level set by relay.toml's `verbosity`.
static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
/// Seconds in a day, for the clock in each line.
const SECONDS_A_DAY: u64 = 86_400;
const SECONDS_AN_HOUR: u64 = 3_600;
const SECONDS_A_MINUTE: u64 = 60;

impl Level {
    /// Every level's name, lowest first.
    pub const NAMES: [&str; 4] = ["error", "warn", "info", "debug"];

    /// `error`, `warn`, `info` or `debug`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "error" => Some(Level::Error),
            "warn" => Some(Level::Warn),
            "info" => Some(Level::Info),
            "debug" => Some(Level::Debug),
            _ => None,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Level::Error => "ERROR",
            Level::Warn => "WARN ",
            Level::Info => "INFO ",
            Level::Debug => "DEBUG",
        }
    }
}

/// Sets how much the log shows from now on.
pub fn set_level(level: Level) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

/// Writes `message` at `level`, if the log shows that level.
pub fn write(level: Level, message: &str) {
    if level as u8 > LEVEL.load(Ordering::Relaxed) {
        return;
    }
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
        % SECONDS_A_DAY;
    eprintln!(
        "{:02}:{:02}:{:02} {} {message}",
        seconds / SECONDS_AN_HOUR,
        seconds % SECONDS_AN_HOUR / SECONDS_A_MINUTE,
        seconds % SECONDS_A_MINUTE,
        level.word()
    );
}

/// [`write`] at [`Level::Info`].
pub fn info(message: &str) {
    write(Level::Info, message);
}

/// [`write`] at [`Level::Warn`].
pub fn warn(message: &str) {
    write(Level::Warn, message);
}

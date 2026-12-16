// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's console log: one line per thing that happened, `time  topic  message`, coloured
//! in a terminal. How much shows is the verbosity: a level for everything (`verbosity info`), and
//! optionally another for one topic (`verbosity debug script`). While the interactive console
//! runs, lines print above its prompt.
//!
//! ```text
//! 14:02:11  server    Vice Roleplay on 0.0.0.0:46060 · 8 slots
//! 14:02:12  resource  core started · 3 scripts
//! 14:02:40  player    Ana joined · #1 @ana
//! ```
use std::{
    collections::BTreeMap,
    fmt,
    io::{IsTerminal, Write},
    sync::{
        Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Level {
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4,
    Trace = 5,
}

impl Level {
    pub const ALL: [Level; 5] = [
        Level::Error,
        Level::Warn,
        Level::Info,
        Level::Debug,
        Level::Trace,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warn => "warn",
            Level::Info => "info",
            Level::Debug => "debug",
            Level::Trace => "trace",
        }
    }

    /// What each level adds, for `help verbosity` and completion.
    pub fn describe(self) -> &'static str {
        match self {
            Level::Error => "only what went wrong",
            Level::Warn => "and what may go wrong",
            Level::Info => "and what happens: starts, joins, commands (the default)",
            Level::Debug => "and hooks, heartbeats, settings and resource output in detail",
            Level::Trace => "and every event handed to resources",
        }
    }

    pub fn parse(text: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| {
            l.name().eq_ignore_ascii_case(text) || (text == "warning" && *l == Level::Warn)
        })
    }

    fn from_u8(value: u8) -> Level {
        Level::ALL
            .into_iter()
            .find(|l| *l as u8 == value)
            .unwrap_or(Level::Info)
    }
}

/// The topics lines are filed under, with what they cover.
pub const TOPICS: [(&str, &str); 11] = [
    ("server", "starting, stopping, the address and slots"),
    ("portal", "the license, heartbeats, assets"),
    ("player", "joins, leaves, sign-ins"),
    ("admin", "kicks, bans and who may run admin commands"),
    ("resource", "resources starting, stopping and failing"),
    ("script", "what resources print, and their errors"),
    (
        "hook",
        "event handlers, net events and commands resources register",
    ),
    ("event", "events handed to resources"),
    ("command", "commands run from the console or by players"),
    ("setting", "settings and variables changed"),
    (
        "money",
        "balances changed on the console, refused changes, the money database",
    ),
];

static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
static TOPIC_LEVELS: RwLock<BTreeMap<&'static str, Level>> = RwLock::new(BTreeMap::new());
static COLOR: OnceLock<bool> = OnceLock::new();
/// Where lines go while the interactive console runs (above its prompt).
/// Where lines go instead of stderr (the console's printer).
type Sink = Box<dyn Fn(String) + Send>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static QUIET: AtomicBool = AtomicBool::new(false);

pub fn level() -> Level {
    Level::from_u8(LEVEL.load(Ordering::Relaxed))
}

pub fn set_level(level: Level) {
    LEVEL.store(level as u8, Ordering::Relaxed);
}

/// The topics with a level of their own.
pub fn topic_levels() -> Vec<(&'static str, Level)> {
    TOPIC_LEVELS
        .read()
        .map(|map| map.iter().map(|(k, v)| (*k, *v)).collect())
        .unwrap_or_default()
}

/// Gives `topic` its own level; `None` returns it to the overall one. False for an unknown topic.
pub fn set_topic_level(topic: &str, level: Option<Level>) -> bool {
    let Some((name, _)) = TOPICS.iter().find(|(name, _)| *name == topic) else {
        return false;
    };
    if let Ok(mut map) = TOPIC_LEVELS.write() {
        match level {
            Some(level) => map.insert(name, level),
            None => map.remove(name),
        };
    }
    true
}

pub fn enabled(level: Level, topic: &str) -> bool {
    if QUIET.load(Ordering::Relaxed) {
        return false;
    }
    let limit = TOPIC_LEVELS
        .read()
        .ok()
        .and_then(|map| map.get(topic).copied())
        .unwrap_or_else(self::level);
    level <= limit
}

/// No output at all (tests that start servers).
pub fn silence() {
    QUIET.store(true, Ordering::Relaxed);
}

/// Colours when standard error is a terminal and NO_COLOR is unset. On Windows this also turns on
/// the console's escape-code handling.
pub fn color() -> bool {
    *COLOR.get_or_init(|| {
        std::env::var_os("NO_COLOR").is_none()
            && std::io::stderr().is_terminal()
            && enable_escape_codes()
    })
}

#[cfg(windows)]
fn enable_escape_codes() -> bool {
    crossterm::ansi_support::supports_ansi()
}

#[cfg(not(windows))]
fn enable_escape_codes() -> bool {
    true
}

/// Lines go to `sink` until `release_sink` (the console's printer).
pub(crate) fn capture(sink: impl Fn(String) + Send + 'static) {
    if let Ok(mut slot) = SINK.lock() {
        *slot = Some(Box::new(sink));
    }
}

pub(crate) fn release_sink() {
    if let Ok(mut slot) = SINK.lock() {
        *slot = None;
    }
}

const RESET: &str = "\x1b[0m";
const DIM: &str = "\x1b[2m";

fn topic_color(topic: &str) -> &'static str {
    match topic {
        "server" => "\x1b[38;5;213m",
        "portal" => "\x1b[38;5;141m",
        "player" => "\x1b[38;5;79m",
        "admin" => "\x1b[38;5;209m",
        "resource" => "\x1b[38;5;75m",
        "script" => "\x1b[38;5;110m",
        "hook" => "\x1b[38;5;104m",
        "event" => "\x1b[38;5;244m",
        "command" => "\x1b[38;5;222m",
        "setting" => "\x1b[38;5;180m",
        _ => "\x1b[38;5;250m",
    }
}

/// One line as the console shows it.
pub fn format_line(level: Level, topic: &str, message: &str, color: bool, clock: &str) -> String {
    // One line each: a message with line breaks continues indented under itself.
    let message = message.trim_end().replace('\n', "\n                    ");
    if !color {
        let mark = match level {
            Level::Error => "error: ",
            Level::Warn => "warning: ",
            _ => "",
        };
        return format!("{clock}  {topic:<8}  {mark}{message}");
    }
    let (mark, body) = match level {
        Level::Error => (
            "\x1b[1;38;5;203merror\x1b[0m\x1b[38;5;203m ",
            "\x1b[38;5;203m",
        ),
        Level::Warn => (
            "\x1b[1;38;5;221mwarning\x1b[0m\x1b[38;5;221m ",
            "\x1b[38;5;221m",
        ),
        Level::Info => ("", ""),
        Level::Debug => ("", "\x1b[38;5;246m"),
        Level::Trace => ("", DIM),
    };
    format!(
        "{DIM}{clock}{RESET}  {}{topic:<8}{RESET}  {mark}{body}{message}{RESET}",
        topic_color(topic)
    )
}

/// The local time of day, `HH:MM:SS`.
fn clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

pub fn write(level: Level, topic: &str, args: fmt::Arguments<'_>) {
    let line = format_line(level, topic, &args.to_string(), color(), &clock());
    if let Ok(slot) = SINK.lock()
        && let Some(sink) = slot.as_ref()
    {
        sink(line);
        return;
    }
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// `romevi_server::info!("player", "{name} joined")`: a line when `topic` shows `info`.
#[macro_export]
macro_rules! info {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled($crate::log::Level::Info, $topic) {
            $crate::log::write($crate::log::Level::Info, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! warn {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled($crate::log::Level::Warn, $topic) {
            $crate::log::write($crate::log::Level::Warn, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! error {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled($crate::log::Level::Error, $topic) {
            $crate::log::write($crate::log::Level::Error, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! debug {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled($crate::log::Level::Debug, $topic) {
            $crate::log::write($crate::log::Level::Debug, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! trace {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled($crate::log::Level::Trace, $topic) {
            $crate::log::write($crate::log::Level::Trace, $topic, format_args!($($arg)+))
        }
    };
}

/// Puts the terminal back as it was (the editor's raw mode off) before the process exits.
pub fn restore_terminal() {
    let _ = crossterm::terminal::disable_raw_mode();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_without_colour_read_plainly() {
        assert_eq!(
            format_line(Level::Info, "player", "Ana joined", false, "14:02:11"),
            "14:02:11  player    Ana joined"
        );
        assert_eq!(
            format_line(
                Level::Warn,
                "portal",
                "heartbeat failed\n",
                false,
                "14:02:11"
            ),
            "14:02:11  portal    warning: heartbeat failed"
        );
        let coloured = format_line(Level::Error, "resource", "core failed", true, "14:02:11");
        assert!(
            coloured.contains("error")
                && coloured.contains("core failed")
                && coloured.ends_with(RESET)
        );
    }

    #[test]
    fn levels_parse_and_topics_take_their_own() {
        assert_eq!(Level::parse("DEBUG"), Some(Level::Debug));
        assert_eq!(Level::parse("warning"), Some(Level::Warn));
        assert_eq!(Level::parse("loud"), None);
        assert!(!set_topic_level("nonsense", Some(Level::Trace)));
        assert!(set_topic_level("hook", Some(Level::Trace)));
        assert!(enabled(Level::Trace, "hook") || QUIET.load(Ordering::Relaxed));
        assert!(!enabled(Level::Trace, "player"));
        assert!(set_topic_level("hook", None));
        assert!(!enabled(Level::Trace, "hook"));
    }
}

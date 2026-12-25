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
//!
//! Lines are written by a thread of their own ([`queue`]): logging never waits for the output.
mod queue;

use std::{
    fmt,
    io::{IsTerminal, Write},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};

use queue::Queue;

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
pub const TOPICS: [(&str, &str); 13] = [
    ("server", "starting, stopping, the address and slots"),
    ("portal", "the license, heartbeats, assets"),
    (
        "update",
        "newer server builds: found, downloaded, put in place",
    ),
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
        "reach",
        "the home network's answers, the router's forward, the address outside and punches",
    ),
    (
        "money",
        "balances changed on the console, refused changes, the money database",
    ),
];

/// What a topic's own slot holds while the topic follows the overall level.
const FOLLOWS: u8 = 0;

/// The overall level and each topic's own, as numbers every line reads without a lock. A
/// topic's slot is its place in [`TOPICS`] (the list is fixed); it holds [`FOLLOWS`] while the
/// topic has no level of its own.
struct Levels {
    overall: AtomicU8,
    topics: [AtomicU8; TOPICS.len()],
}

impl Levels {
    const fn new() -> Self {
        Self {
            overall: AtomicU8::new(Level::Info as u8),
            topics: [const { AtomicU8::new(FOLLOWS) }; TOPICS.len()],
        }
    }

    /// A line of `level` under the topic in `slot` (none for a topic not in [`TOPICS`]) shows:
    /// the topic's own level when it has one, else the overall one.
    fn enabled(&self, level: Level, slot: Option<usize>) -> bool {
        let own = slot.map_or(FOLLOWS, |slot| self.topics[slot].load(Ordering::Relaxed));
        let limit = if own == FOLLOWS {
            self.overall.load(Ordering::Relaxed)
        } else {
            own
        };
        level as u8 <= limit
    }

    /// Gives `topic` its own level; `None` returns it to the overall one. False for an unknown
    /// topic.
    fn set_topic(&self, topic: &str, level: Option<Level>) -> bool {
        let Some(slot) = topic_slot(topic) else {
            return false;
        };
        let own = level.map_or(FOLLOWS, |level| level as u8);
        self.topics[slot].store(own, Ordering::Relaxed);
        true
    }

    /// The topics with a level of their own, by name.
    fn topic_levels(&self) -> Vec<(&'static str, Level)> {
        let mut levels: Vec<(&'static str, Level)> = TOPICS
            .iter()
            .zip(&self.topics)
            .filter_map(|((name, _), own)| {
                let own = own.load(Ordering::Relaxed);
                (own != FOLLOWS).then(|| (*name, Level::from_u8(own)))
            })
            .collect();
        levels.sort_by_key(|(name, _)| *name);
        levels
    }
}

static LEVELS: Levels = Levels::new();
static COLOR: OnceLock<bool> = OnceLock::new();
/// Where lines go while the interactive console runs (above its prompt).
/// Where lines go instead of stderr (the console's printer).
type Sink = Box<dyn Fn(String) + Send>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static QUIET: AtomicBool = AtomicBool::new(false);
/// The lines on their way to the sink or stderr; started with the first line (none when its
/// thread could not start: then lines are written where they are logged).
static QUEUE: OnceLock<Option<Queue>> = OnceLock::new();

/// How many lines wait for the output before more are dropped (and counted).
const QUEUE_LINES: usize = 4096;

/// How long the last lines may take to go out before the process exits, when the output is
/// slow or stuck.
const FLUSH_WITHIN: Duration = Duration::from_secs(2);

pub fn level() -> Level {
    Level::from_u8(LEVELS.overall.load(Ordering::Relaxed))
}

pub fn set_level(level: Level) {
    LEVELS.overall.store(level as u8, Ordering::Relaxed);
}

/// The topics with a level of their own.
pub fn topic_levels() -> Vec<(&'static str, Level)> {
    LEVELS.topic_levels()
}

/// Gives `topic` its own level; `None` returns it to the overall one. False for an unknown topic.
pub fn set_topic_level(topic: &str, level: Option<Level>) -> bool {
    LEVELS.set_topic(topic, level)
}

/// The place of `topic` in [`TOPICS`]; none for a topic not there. A `const fn`, so the log's
/// macros find a literal topic's slot when the server is built.
pub const fn topic_slot(topic: &str) -> Option<usize> {
    let mut slot = 0;
    while slot < TOPICS.len() {
        if same_text(TOPICS[slot].0, topic) {
            return Some(slot);
        }
        slot += 1;
    }
    None
}

/// `a == b`, in a `const fn`.
const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut index = 0;
    while index < a.len() {
        if a[index] != b[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// A line of `level` under `topic` shows.
pub fn enabled(level: Level, topic: &str) -> bool {
    enabled_in(level, topic_slot(topic))
}

/// A line of `level` under the topic in `slot` of [`TOPICS`] ([`topic_slot`]; none for another
/// topic) shows: what the log's macros ask, with the slot found when the server is built.
pub fn enabled_in(level: Level, slot: Option<usize>) -> bool {
    !QUIET.load(Ordering::Relaxed) && LEVELS.enabled(level, slot)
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
        "update" => "\x1b[38;5;150m",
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

/// Logs one line: queued for the log's own thread, never waiting for the output.
pub fn write(level: Level, topic: &str, args: fmt::Arguments<'_>) {
    let line = format_line(level, topic, &args.to_string(), color(), &clock());
    match queue() {
        Some(queue) => {
            queue.push(line);
        }
        None => output(line),
    }
}

/// The log's queue, its thread started with the first line.
fn queue() -> Option<&'static Queue> {
    QUEUE
        .get_or_init(|| Queue::start(QUEUE_LINES, Box::new(output), dropped_line))
        .as_ref()
}

/// Writes one line out: to the console's printer while it runs, else to stderr.
fn output(line: String) {
    if let Ok(slot) = SINK.lock()
        && let Some(sink) = slot.as_ref()
    {
        sink(line);
        return;
    }
    let _ = writeln!(std::io::stderr().lock(), "{line}");
}

/// The line that says how many lines the full queue dropped.
fn dropped_line(dropped: u64) -> String {
    let message = format!("{dropped} log lines dropped: the output was too slow");
    format_line(Level::Warn, "server", &message, color(), &clock())
}

/// Waits for the lines logged so far to be written, up to [`FLUSH_WITHIN`] when the output is
/// stuck. Called before the process exits.
pub fn flush() {
    if let Some(Some(queue)) = QUEUE.get() {
        queue.flush(FLUSH_WITHIN);
    }
}

/// `romevi_server::info!("player", "{name} joined")`: a line when `topic` shows `info`.
#[macro_export]
macro_rules! info {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled_in($crate::log::Level::Info, const { $crate::log::topic_slot($topic) }) {
            $crate::log::write($crate::log::Level::Info, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! warn {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled_in($crate::log::Level::Warn, const { $crate::log::topic_slot($topic) }) {
            $crate::log::write($crate::log::Level::Warn, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! error {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled_in($crate::log::Level::Error, const { $crate::log::topic_slot($topic) }) {
            $crate::log::write($crate::log::Level::Error, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! debug {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled_in($crate::log::Level::Debug, const { $crate::log::topic_slot($topic) }) {
            $crate::log::write($crate::log::Level::Debug, $topic, format_args!($($arg)+))
        }
    };
}

#[macro_export]
macro_rules! trace {
    ($topic:literal, $($arg:tt)+) => {
        if $crate::log::enabled_in($crate::log::Level::Trace, const { $crate::log::topic_slot($topic) }) {
            $crate::log::write($crate::log::Level::Trace, $topic, format_args!($($arg)+))
        }
    };
}

/// Writes out the lines still queued ([`flush`]) and puts the terminal back as it was (the
/// editor's raw mode off) before the process exits.
pub fn restore_terminal() {
    flush();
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

    /// `enabled` before the levels were kept in atomics (O-S6), but for `QUIET`: the overall
    /// level, and the topics' own in a map behind a lock. Kept to prove the two agree.
    fn enabled_reference(
        overall: Level,
        topics: &std::sync::RwLock<std::collections::BTreeMap<&'static str, Level>>,
        level: Level,
        topic: &str,
    ) -> bool {
        let limit = topics
            .read()
            .ok()
            .and_then(|map| map.get(topic).copied())
            .unwrap_or(overall);
        level <= limit
    }

    /// `set_topic_level` before O-S6, on the reference's map.
    fn set_reference(
        topics: &std::sync::RwLock<std::collections::BTreeMap<&'static str, Level>>,
        topic: &str,
        level: Option<Level>,
    ) -> bool {
        let Some((name, _)) = TOPICS.iter().find(|(name, _)| *name == topic) else {
            return false;
        };
        if let Ok(mut map) = topics.write() {
            match level {
                Some(level) => map.insert(name, level),
                None => map.remove(name),
            };
        }
        true
    }

    #[test]
    fn levels_in_atomics_show_what_the_locked_map_showed_for_every_level_and_topic() {
        // Every topic, and some that are not topics.
        let topics: Vec<&str> = TOPICS
            .iter()
            .map(|(name, _)| *name)
            .chain(["net", "nonsense", "", "Player"])
            .collect();
        let settings: Vec<Option<Level>> = [None].into_iter().chain(Level::ALL.map(Some)).collect();
        let mut checked = 0;
        // Each overall level, with one topic set to each of its own levels (or none), then with
        // every topic set at once, each to another level.
        for overall in Level::ALL {
            let mut cases: Vec<Vec<(&str, Option<Level>)>> = Vec::new();
            for topic in &topics {
                for own in &settings {
                    cases.push(vec![(topic, *own)]);
                }
            }
            for shift in 0..settings.len() {
                let all = topics.iter().enumerate();
                cases.push(
                    all.map(|(index, topic)| (*topic, settings[(index + shift) % settings.len()]))
                        .collect(),
                );
            }
            for case in cases {
                let levels = Levels::new();
                levels.overall.store(overall as u8, Ordering::Relaxed);
                let reference = std::sync::RwLock::new(std::collections::BTreeMap::new());
                for (topic, own) in &case {
                    assert_eq!(
                        levels.set_topic(topic, *own),
                        set_reference(&reference, topic, *own),
                        "{topic}"
                    );
                }
                let listed: Vec<(&str, Level)> = reference
                    .read()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (*k, *v))
                    .collect();
                assert_eq!(levels.topic_levels(), listed, "{case:?}");
                for level in Level::ALL {
                    for topic in &topics {
                        assert_eq!(
                            levels.enabled(level, topic_slot(topic)),
                            enabled_reference(overall, &reference, level, topic),
                            "{level:?} under {topic:?}, overall {overall:?}, set {case:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        eprintln!("{checked} levels and topics agree with the locked map");
    }

    #[test]
    fn the_macros_find_a_topic_s_slot_when_built() {
        const PLAYER: Option<usize> = topic_slot("player");
        const UNKNOWN: Option<usize> = topic_slot("net");
        assert_eq!(PLAYER.map(|slot| TOPICS[slot].0), Some("player"));
        assert_eq!(UNKNOWN, None);
        for (slot, (name, _)) in TOPICS.iter().enumerate() {
            assert_eq!(topic_slot(name), Some(slot));
        }
    }
}

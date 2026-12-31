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
    borrow::Cow,
    fmt,
    io::{IsTerminal, Write},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError},
    },
    time::{Duration, Instant},
};

pub(crate) mod heard;
mod kept;
mod terminal;
pub use kept::{Batch, Entry, Follower, MOST_KEPT, follow};
use terminal::{Colours, safe};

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

    /// Every level's name, lowest first.
    pub const NAMES: [&str; 5] = [
        Level::Error.name(),
        Level::Warn.name(),
        Level::Info.name(),
        Level::Debug.name(),
        Level::Trace.name(),
    ];

    pub const fn name(self) -> &'static str {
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
pub const TOPICS: [(&str, &str); 15] = [
    ("server", "starting, stopping, the address and slots"),
    ("portal", "the license, heartbeats, assets"),
    (
        "update",
        "newer server builds: found, downloaded, put in place",
    ),
    ("player", "joins, leaves, sign-ins"),
    ("admin", "kicks, bans and who may run admin commands"),
    ("resource", "resources starting, stopping and failing"),
    ("mods", "the server's mods: chosen, changed, blocked"),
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
    (
        "rcon",
        "the console from elsewhere: who signed in, what they ran, what was refused",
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
/// Where lines go instead of stderr (the console's printer).
type Sink = Box<dyn Fn(String) + Send>;
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static QUIET: AtomicBool = AtomicBool::new(false);
/// The lines on their way to the log's thread, once it runs.
static LINES: OnceLock<SyncSender<Passed>> = OnceLock::new();
/// Where a copy of every line goes, once something keeps them ([`copy_to`]).
static COPY: OnceLock<SyncSender<Copied>> = OnceLock::new();
/// The lines left out since the last one printed: too many waited.
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);

/// The most lines that wait for a console that stands still (text marked in its window, or a
/// file on a slow disk behind it).
const MOST_WAITING: usize = 4096;
/// How long [`flush`] waits for a console that stands still.
const FLUSH_WITHIN: Duration = Duration::from_secs(1);
/// How often [`flush`] looks for room in a full queue.
const ROOM_LOOK_EVERY: Duration = Duration::from_millis(5);

/// A line for who keeps them, as it was said.
#[derive(Clone, Debug)]
pub(crate) struct Copied {
    pub(crate) level: Level,
    pub(crate) topic: String,
    pub(crate) message: String,
}

/// Every line that shows from now on goes to `lines` too, once; one it has no room for is left
/// out, so nobody waits.
pub(crate) fn copy_to(lines: SyncSender<Copied>) {
    let _ = COPY.set(lines);
}

/// What the log's thread is passed.
enum Passed {
    Line(String),
    /// Answered once every line before it is printed.
    Flush(SyncSender<()>),
}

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
    shows(level, slot) || (level <= Level::Info && heard::wants(level))
}

/// The console shows a line of `level` under the topic in `slot`.
fn shows(level: Level, slot: Option<usize>) -> bool {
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

/// A message as the log keeps it (the kept lines, copies, an answer heard elsewhere) and as the
/// terminal shows it.
struct Said<'a> {
    kept: Cow<'a, str>,
    shown: Cow<'a, str>,
}

/// An ordinary message: every control character in it is written out, colour codes too.
fn ordinary(message: &str) -> Said<'_> {
    let safe = safe(message, Colours::WrittenOut);
    Said {
        kept: safe.clone(),
        shown: safe,
    }
}

/// What a resource printed: its colours show in a terminal that shows colours and are left out
/// everywhere else; every other control character is written out.
fn printed(message: &str, color: bool) -> Said<'_> {
    let kept = safe(message, Colours::Removed);
    let shown = if color {
        safe(message, Colours::Shown)
    } else {
        kept.clone()
    };
    Said { kept, shown }
}

pub fn write(level: Level, topic: &str, args: fmt::Arguments<'_>) {
    let message = args.to_string();
    pass(level, topic, ordinary(&message));
}

/// A line a resource printed, under `script` at `info`: its colours show only in a terminal.
pub fn print(resource: &str, message: &str) {
    const SCRIPT: Option<usize> = topic_slot("script");
    if enabled_in(Level::Info, SCRIPT) {
        let line = format!("{resource} · {message}");
        pass(Level::Info, "script", printed(&line, color()));
    }
}

/// Hands `said` to who listens, keeps it, copies it and prints it.
fn pass(level: Level, topic: &str, said: Said<'_>) {
    if heard::wants(level) {
        heard::say(&said.kept);
        // It may have come here for that alone.
        if !shows(level, topic_slot(topic)) {
            return;
        }
    }
    kept::add(level, topic, &said.kept);
    let line = format_line(level, topic, &said.shown, color(), &clock());
    if let Some(copies) = COPY.get() {
        let _ = copies.try_send(Copied {
            level,
            topic: topic.to_owned(),
            message: said.kept.into_owned(),
        });
    }
    let Some(lines) = LINES.get() else {
        return print_now(line);
    };
    match lines.try_send(Passed::Line(line)) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            LEFT_OUT.fetch_add(1, Ordering::Relaxed);
        }
        Err(TrySendError::Disconnected(passed)) => {
            if let Passed::Line(line) = passed {
                print_now(line);
            }
        }
    }
}

/// From now on a thread of the log's own prints its lines: a console that stands still holds up
/// nobody who has something to say.
pub fn print_behind() {
    let (send, lines) = std::sync::mpsc::sync_channel(MOST_WAITING);
    let started = std::thread::Builder::new()
        .name("romevi-log".into())
        .spawn(move || print_all(&lines));
    if started.is_ok() {
        let _ = LINES.set(send);
    }
}

/// The log's thread.
fn print_all(lines: &Receiver<Passed>) {
    for passed in lines {
        let left_out = LEFT_OUT.swap(0, Ordering::Relaxed);
        if left_out > 0 {
            let said = format!("{left_out} lines were left out: the console stood still");
            print_now(format_line(Level::Warn, "server", &said, color(), &clock()));
        }
        match passed {
            Passed::Line(line) => print_now(line),
            Passed::Flush(answer) => {
                let _ = answer.try_send(());
            }
        }
    }
}

/// Waits until the lines so far are printed, a second at most: before the process exits.
pub fn flush() {
    if let Some(lines) = LINES.get() {
        flushed(lines, FLUSH_WITHIN);
    }
}

/// Whether everything in `lines` so far was printed `within` that time, waiting for room when
/// the queue is full.
fn flushed(lines: &SyncSender<Passed>, within: Duration) -> bool {
    let until = Instant::now() + within;
    let (answer, printed) = std::sync::mpsc::sync_channel(1);
    let mut asked = Passed::Flush(answer);
    loop {
        match lines.try_send(asked) {
            Ok(()) => break,
            Err(TrySendError::Full(back)) if Instant::now() < until => asked = back,
            Err(_) => return false,
        }
        std::thread::sleep(ROOM_LOOK_EVERY);
    }
    let left = until.saturating_duration_since(Instant::now());
    printed.recv_timeout(left).is_ok()
}

/// Prints one line now, on this thread.
fn print_now(line: String) {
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

/// Prints what waits, then puts the terminal back as it was (the editor's raw mode off), before
/// the process exits.
pub fn restore_terminal() {
    flush();
    let _ = crossterm::terminal::disable_raw_mode();
}

#[cfg(test)]
mod print_tests;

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
    fn a_flush_waits_for_room_and_gives_up_on_a_console_that_stands_still() {
        let (lines, waiting) = std::sync::mpsc::sync_channel(1);
        lines.try_send(Passed::Line(String::new())).unwrap();
        // Nobody prints, and the queue is full.
        assert!(!flushed(&lines, Duration::ZERO));
        let printer = std::thread::spawn(move || {
            let mut printed = 0;
            for passed in &waiting {
                match passed {
                    Passed::Line(_) => printed += 1,
                    Passed::Flush(answer) => answer.send(()).unwrap(),
                }
            }
            printed
        });
        assert!(flushed(&lines, Duration::from_secs(600)));
        drop(lines);
        assert_eq!(printer.join().unwrap(), 1);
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

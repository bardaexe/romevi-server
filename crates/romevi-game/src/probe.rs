// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Development probes for the world and economy work: off unless the `ROMEVI_WORLD_PROBE`
//! environment variable names what to do. Never on for players: the launcher does not set it.
//!
//! The variable is a list separated by commas (or spaces):
//!
//! - `starts`: once free roam has begun, every script start the game asks for is logged (hash,
//!   allowed or refused), not only the first refusal of each script;
//! - `saves`: the game's save requests are counted (`_REQUEST_AUTO_SAVE`, `_REQUEST_SCRIPT_SAVE`:
//!   their native handlers get a logging hook at attach, which only counts), and with them
//!   `_QUEUE_SAVEGAME_OPERATION`, the third way a script asks for a save;
//! - `events`: the game's own street events nobody has tried on a server yet may be hosted too
//!   ([`crate::script::events`]), when the server allows this game to host. Implies `starts`;
//! - `gas-stations`: the game's shop service may run in free roam for gas stations, and for no
//!   other place ([`crate::gas_probe`]). Implies `starts`;
//! - `nostarthook`: the hook on the script starts is left out, as on a build it does not know;
//! - `forced-save`: the game starts as a continued game, without a save and without a load (the
//!   crash guard `forced-save-continue`), until the in-game tests show it joins as before;
//! - `unlocks`: how many of the game's unlocks each kind has, how many the game opened itself
//!   and how many the server's settings open, and which ids of no known kind the game asks about
//!   ([`crate::unlocks`]);
//! - `assets`: a server's files for stock assets go through a round and back
//!   (`crate::stream`), by their full path instead of the runtime's drive;
//! - a script's name hash, 8 hex digits (`9866AF61`): that script may start, and run, in free
//!   roam. Implies `starts`.
//!
//! Anything else in the list is ignored, with a warning. `1` alone means `starts,saves`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use romevi_abi::Regs;

use crate::image::Image;

/// The environment variable the probe reads at attach.
pub const ENV: &str = "ROMEVI_WORLD_PROBE";
/// At most this many scripts may be allowed by the probe.
pub const MAX_ALLOWED: usize = 64;
/// The hex digits of a program hash named in the probe setting.
const HASH_DIGITS: usize = 8;
/// At most this many starts wait for [`starts`]; more are counted and dropped.
pub const MAX_STARTS: usize = 256;

/// The native handlers of the save requests in this build, and their first bytes
/// (`push rsi; push rdi; sub rsp, 0x28`: whole instructions, position independent).
pub const AUTO_SAVE: u64 = 0x446_0FB0;
pub const SCRIPT_SAVE: u64 = 0x446_1180;
pub const QUEUE_SAVE: u64 = 0x3E8_EB30;
pub const SAVE_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];

/// What the variable asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    pub starts: bool,
    pub saves: bool,
    /// Street events not tried yet may be hosted too (`crate::script::events`).
    pub events: bool,
    /// The game's gas stations may run (`crate::gas_probe`).
    pub gas_stations: bool,
    /// The start hook is left out.
    pub no_start_hook: bool,
    /// The game starts as a continued one (`crate::guards`, `forced-save-continue`).
    pub forced_save: bool,
    pub unlocks: bool,
    /// The streamed assets' round trip.
    pub assets: bool,
    pub allowed: Vec<u32>,
    /// Words that meant nothing, for the log.
    pub ignored: Vec<String>,
}

impl Probe {
    /// Read the variable's value.
    pub fn parse(value: &str) -> Self {
        let mut probe = Self::default();
        for word in value
            .split([',', ' ', ';'])
            .map(str::trim)
            .filter(|w| !w.is_empty())
        {
            match word.to_ascii_lowercase().as_str() {
                "0" => {}
                "1" => {
                    probe.starts = true;
                    probe.saves = true;
                }
                "starts" => probe.starts = true,
                "saves" => probe.saves = true,
                "events" => {
                    probe.events = true;
                    probe.starts = true;
                }
                "gas-stations" => {
                    probe.gas_stations = true;
                    probe.starts = true;
                }
                "nostarthook" => probe.no_start_hook = true,
                "forced-save" => probe.forced_save = true,
                "unlocks" => probe.unlocks = true,
                "assets" => probe.assets = true,
                other => {
                    let hex = other.strip_prefix("0x").unwrap_or(other);
                    match u32::from_str_radix(hex, 16) {
                        Ok(hash) if hex.len() == HASH_DIGITS && hash != 0 => {
                            if !probe.allowed.contains(&hash) && probe.allowed.len() < MAX_ALLOWED {
                                probe.allowed.push(hash);
                            }
                            probe.starts = true;
                        }
                        _ => probe.ignored.push(word.to_owned()),
                    }
                }
            }
        }
        probe
    }

    /// Whether it does anything.
    pub fn on(&self) -> bool {
        self.starts
            || self.saves
            || self.forced_save
            || self.unlocks
            || self.assets
            || self.no_start_hook
    }
}

static PROBE: OnceLock<Probe> = OnceLock::new();

/// Settle the probe once, at attach, from the variable's value (`None`: not set). Later calls
/// change nothing. Returns what is in force.
pub fn configure(value: Option<&str>) -> &'static Probe {
    PROBE.get_or_init(|| value.map(Probe::parse).unwrap_or_default())
}

fn current() -> Option<&'static Probe> {
    PROBE.get().filter(|p| p.on())
}

/// Whether the probe asks for the continued start.
pub fn forced_save() -> bool {
    current().is_some_and(|p| p.forced_save)
}

/// Whether the unlocks are to be counted for the log.
pub fn unlocks() -> bool {
    current().is_some_and(|p| p.unlocks)
}

/// Whether the streamed assets' round trip is tried.
pub fn assets() -> bool {
    current().is_some_and(|p| p.assets)
}

/// Whether the probe lets the script `hash` start and run in free roam.
pub fn allows(hash: u32) -> bool {
    current().is_some_and(|p| p.allowed.contains(&hash))
}

/// Whether the probe lets street events nobody tried yet be hosted.
pub fn events() -> bool {
    current().is_some_and(|p| p.events)
}

/// Whether the probe leaves the start hook out.
pub fn no_start_hook() -> bool {
    current().is_some_and(|p| p.no_start_hook)
}

/// One start asked for once free roam had begun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    pub hash: u32,
    /// The entry asked for: which place of the program.
    pub entry: u32,
    /// Where its boxed arguments are; 0 when it has none. The game may move or free them once
    /// the start is over: only for a guarded read in the same frame.
    pub argument: u64,
    pub allowed: bool,
    /// The thread the game started; 0 when it was refused or the game started none.
    pub thread: u32,
}

struct Starts {
    queue: Vec<Start>,
    dropped: u64,
}

static STARTS: Mutex<Starts> = Mutex::new(Starts {
    queue: Vec::new(),
    dropped: 0,
});

fn starts_lock() -> MutexGuard<'static, Starts> {
    STARTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the probe lets the game's gas stations run.
pub fn gas_stations() -> bool {
    current().is_some_and(|p| p.gas_stations)
}

/// From the start hook, on whichever thread starts the script: keep it for the log.
pub fn started(start: Start) {
    if !current().is_some_and(|p| p.starts) {
        return;
    }
    crate::gas_probe::started(start.hash, start.thread);
    let mut starts = starts_lock();
    if starts.queue.len() < MAX_STARTS {
        starts.queue.push(start);
    } else {
        starts.dropped += 1;
    }
}

/// The starts since the last call, and how many were dropped in all.
pub fn starts() -> (Vec<Start>, u64) {
    let mut starts = starts_lock();
    (std::mem::take(&mut starts.queue), starts.dropped)
}

static AUTO_SAVES: AtomicU64 = AtomicU64::new(0);
static SCRIPT_SAVES: AtomicU64 = AtomicU64::new(0);
static QUEUED_SAVES: AtomicU64 = AtomicU64::new(0);

/// How many save requests the game's scripts made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saves {
    pub auto: u64,
    pub script: u64,
    pub queued: u64,
}

/// The save requests counted so far.
pub fn saves() -> Saves {
    Saves {
        auto: AUTO_SAVES.load(Ordering::Relaxed),
        script: SCRIPT_SAVES.load(Ordering::Relaxed),
        queued: QUEUED_SAVES.load(Ordering::Relaxed),
    }
}

unsafe extern "C" fn auto_save(_: *mut Regs) {
    AUTO_SAVES.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn script_save(_: *mut Regs) {
    SCRIPT_SAVES.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn queue_save(_: *mut Regs) {
    QUEUED_SAVES.fetch_add(1, Ordering::Relaxed);
}

/// Hook the save requests' handlers (only counting), when the probe asks for `saves`. Only while
/// the runtime is attaching the framework. Returns the runtime's code for each (0: hooked), or
/// nothing when the probe does not ask.
pub fn install(image: &Image) -> Option<[(&'static str, i32); 3]> {
    if !current().is_some_and(|p| p.saves) {
        return None;
    }
    let host = image.host();
    let mut codes = [
        ("_REQUEST_AUTO_SAVE", -1),
        ("_REQUEST_SCRIPT_SAVE", -1),
        ("_QUEUE_SAVEGAME_OPERATION", -1),
    ];
    for ((_, code), (site, before)) in codes.iter_mut().zip([
        (AUTO_SAVE, auto_save as romevi_abi::Before),
        (SCRIPT_SAVE, script_save as romevi_abi::Before),
        (QUEUE_SAVE, queue_save as romevi_abi::Before),
    ]) {
        if image.read::<{ SAVE_PROLOGUE.len() }>(image.at(site)) != Some(SAVE_PROLOGUE) {
            continue;
        }
        // SAFETY: the runtime checks the prologue bytes before patching; the callback only
        // counts and touches no register.
        *code = unsafe {
            (host.hook)(
                image.at(site),
                SAVE_PROLOGUE.as_ptr(),
                SAVE_PROLOGUE.len(),
                before,
            )
        };
    }
    Some(codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_names_what_to_do() {
        assert!(!Probe::parse("").on());
        assert!(!Probe::parse("0").on());
        let all = Probe::parse("1");
        assert!(all.starts && all.saves && all.allowed.is_empty());
        assert!(
            !all.forced_save,
            "the continued start is only on when named"
        );
        let continued = Probe::parse("starts,saves,forced-save");
        assert!(continued.forced_save && continued.on() && continued.ignored.is_empty());
        assert!(!Probe::parse("saves").forced_save);
        assert!(!all.gas_stations, "gas stations only when named");
        let gas = Probe::parse("gas-stations");
        assert!(gas.gas_stations && gas.starts && gas.allowed.is_empty());
        let some = Probe::parse("saves, 9866af61 0x0E8E47D1;nonsense,12345");
        assert!(some.saves && some.starts);
        assert_eq!(some.allowed, [0x9866_AF61, 0x0E8E_47D1]);
        assert_eq!(some.ignored, ["nonsense", "12345"]);
        let events = Probe::parse("events,saves");
        assert!(events.events && events.starts && events.saves && !events.no_start_hook);
        assert!(events.allowed.is_empty() && events.ignored.is_empty());
        let no_hook = Probe::parse("nostarthook");
        assert!(no_hook.on() && no_hook.no_start_hook && !no_hook.starts);
        assert!(!all.events && !all.no_start_hook, "only on when named");
        let only = Probe::parse("starts");
        assert!(only.starts && !only.saves && !only.unlocks);
        let unlocks = Probe::parse("unlocks");
        assert!(unlocks.on() && unlocks.unlocks && !unlocks.starts && !unlocks.saves);
        assert!(!Probe::parse("1").unlocks, "asked for by its name alone");
        let assets = Probe::parse("assets");
        assert!(assets.on() && assets.assets && !assets.starts && !Probe::parse("1").assets);
        assert!(
            Probe::parse("00000000").allowed.is_empty(),
            "no script is 0"
        );
    }

    #[test]
    fn the_handlers_sit_in_the_image() {
        for site in [AUTO_SAVE, SCRIPT_SAVE, QUEUE_SAVE] {
            assert!(site > 0x1000 && site + 16 <= crate::image::MIN_IMAGE_SIZE);
        }
        assert!(SAVE_PROLOGUE.len() >= 5);
    }
}

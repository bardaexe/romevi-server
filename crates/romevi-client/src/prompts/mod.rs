// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's key prompts (`docs/design/KEY-PROMPTS.md`): the framework hooks the title's icon
//! movie and icon class lookups (`romevi_game::prompts`) at attach, serves its own copy of the
//! icon movie (`romevi_prompts::movie`) and answers each live icon with the class to show now:
//! the player's key for that pad control in the situation they are in, or a pad's picture.
//!
//! What it follows: the bindings file the launcher writes (the runtime's description names its variable; read again when
//! it changes), the device used last ([`devices`], [`keys_used`]), and the situation (the game's
//! menus and map from the host, the player's vehicle and seat from natives, once a frame).
//!
//! `ROMEVI_KEY_PROMPTS=0` leaves the runtime's prompts as they are; `ROMEVI_PROMPTS_TRACE=1`
//! logs what the hooks see. Without a bindings file nothing is redirected and the runtime's
//! prompts stay.

mod devices;
mod font;

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use romevi_game::callhook::Entry;
use romevi_game::image::Image;
use romevi_game::prompts::{self as hooks, InMemory, Prompts};
use romevi_prompts::bindings::{Bindings, Shown};
use romevi_prompts::choose::{self, Look, NO_CAP, Now, Table};
use romevi_prompts::device::{self, Device};
use romevi_prompts::icons::{ICON_CLASS, ICONS, is_icon_movie};
use romevi_prompts::labels::{self, Cap};
use romevi_prompts::live::PROBE;
use romevi_prompts::movie::{self, Exports};
use romevi_prompts::pad::PadControl;
use romevi_prompts::rules::{self, Runtime, Situation};
use romevi_prompts::watch::{self, Watch};
use romevi_session::{DRIVER, Ride};

use crate::game::Game;

/// How often the file is read.
const READ_EVERY: Duration = Duration::from_millis(300);
/// How the runtime maps the vehicle keys: ROME VI's own game client has changed them.
fn vehicle_keys() -> Runtime {
    match crate::platform::host::other_runtime() {
        None => Runtime::Fork,
        Some(_) => Runtime::Stock,
    }
}

const CONTROLS: usize = PadControl::ALL.len();
const SITUATIONS: usize = Situation::ALL.len();
const CAP_WORDS: usize = labels::CAPS.div_ceil(64);

/// Whether the hooks redirect: a bindings file has been read.
static ON: AtomicBool = AtomicBool::new(false);
static TRACE: AtomicBool = AtomicBool::new(false);
/// [`Shown`] as `shown_u8` spells it.
static SHOWN: AtomicU8 = AtomicU8::new(0);
/// The keyboard and mouse until a pad is used: one that is only connected can be a virtual one, which a
/// keyboard's or a mouse's own program leaves on the PC.
static DEVICE: AtomicU8 = AtomicU8::new(0);
/// The host's `native_ui` bits, and the situation the player's vehicle and seat give.
static UI: AtomicU32 = AtomicU32::new(0);
static RIDING: AtomicU8 = AtomicU8::new(Situation::Foot as u8);
/// The cap each control shows in each situation, for the movie served.
static TABLE: [[AtomicU16; CONTROLS]; SITUATIONS] =
    [const { [const { AtomicU16::new(NO_CAP) }; CONTROLS] }; SITUATIONS];
/// What the movie served exports; nothing until one is served.
static XBOX: AtomicU64 = AtomicU64::new(0);
static PLAYSTATION: AtomicU64 = AtomicU64::new(0);
static MULTI: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static CAPS: [AtomicU64; CAP_WORDS] = [const { AtomicU64::new(0) }; CAP_WORDS];

/// The bindings read last, for the builds and the table.
static BOUND: Mutex<Option<Bindings>> = Mutex::new(None);
static MOVIES: Mutex<Option<Movies>> = Mutex::new(None);

fn shown_u8(shown: Shown) -> u8 {
    match shown {
        Shown::Auto => 0,
        Shown::Keys => 1,
        Shown::Xbox => 2,
        Shown::PlayStation => 3,
    }
}

fn shown_of(value: u8) -> Shown {
    match value {
        1 => Shown::Keys,
        2 => Shown::Xbox,
        3 => Shown::PlayStation,
        _ => Shown::Auto,
    }
}

fn exports() -> Exports {
    let mut caps = [0; CAP_WORDS];
    for (word, atomic) in caps.iter_mut().zip(&CAPS) {
        *word = atomic.load(Ordering::Relaxed);
    }
    Exports {
        xbox: XBOX.load(Ordering::Relaxed),
        playstation: PLAYSTATION.load(Ordering::Relaxed),
        multi: MULTI.load(Ordering::Relaxed),
        live: LIVE.load(Ordering::Relaxed),
        caps,
    }
}

fn publish_exports(exports: &Exports) {
    // The caps and pictures first, the live classes last: a lookup between the two stores
    // redirects to nothing it cannot find.
    for (word, atomic) in exports.caps.iter().zip(&CAPS) {
        atomic.store(*word, Ordering::Relaxed);
    }
    XBOX.store(exports.xbox, Ordering::Relaxed);
    PLAYSTATION.store(exports.playstation, Ordering::Relaxed);
    MULTI.store(exports.multi, Ordering::Relaxed);
    LIVE.store(exports.live, Ordering::Release);
}

fn publish_table(table: &Table) {
    for (row, atomics) in table.iter().zip(&TABLE) {
        for (cap, atomic) in row.iter().zip(atomics) {
            atomic.store(*cap, Ordering::Relaxed);
        }
    }
}

/// The table again, from the bindings read last and the movie served.
fn refresh_table() {
    let Ok(bound) = BOUND.lock() else { return };
    if let Some(bindings) = bound.as_ref() {
        publish_table(&choose::table(vehicle_keys(), bindings, &exports()));
    }
}

fn situation() -> Situation {
    let ui = UI.load(Ordering::Relaxed);
    if ui & 1 != 0 {
        Situation::Menu
    } else if ui & 2 != 0 {
        Situation::Map
    } else {
        Situation::from_index(usize::from(RIDING.load(Ordering::Relaxed)))
    }
}

fn look() -> Look {
    device::look(
        shown_of(SHOWN.load(Ordering::Relaxed)),
        Device::from_u8(DEVICE.load(Ordering::Relaxed)),
    )
}

/// The movies seen, and the copy built.
#[derive(Default)]
struct Movies {
    /// The title's icon movie, as the store handed it over.
    original: Option<Vec<u8>>,
    /// The names movies loaded the icon movie by (true) or others (false).
    names: HashMap<String, bool>,
    /// The copy served, and the labels of the groups it was built with.
    built: Option<(Groups, &'static [u8])>,
    /// Labels a build was refused with: not tried again.
    refused: Option<Groups>,
}

/// What each multi-control icon reads, by icon number.
type Groups = Vec<(u32, Option<Vec<String>>)>;

fn groups(bindings: &Bindings) -> Groups {
    ICONS
        .iter()
        .filter(|(_, controls)| controls.len() > 1)
        .map(|&(number, controls)| {
            let label = |cap: Cap| labels::label(cap, &font::printed);
            (number, rules::group_labels(bindings, controls, &label))
        })
        .collect()
}

/// Builds the framework's copy of `original`, its multi-control icons lettered with `groups`.
fn build(original: &[u8], groups: &Groups) -> Result<movie::Built, romevi_prompts::icons::Refusal> {
    let fonts = font::Fonts::open();
    let glyph = |character: char| fonts.glyph(character);
    let group = |number: u32| {
        groups
            .iter()
            .find(|(n, _)| *n == number)
            .and_then(|(_, labels)| labels.clone())
    };
    movie::build(
        original,
        &movie::Inputs {
            glyph: &glyph,
            printed: &font::printed,
            group: &group,
        },
    )
}

/// The hooks' handler.
struct Handler;

impl Prompts for Handler {
    fn handed_over(&self, tag: &str, address: usize, bytes: &[u8]) {
        if !is_icon_movie(bytes) {
            return;
        }
        let Ok(mut movies) = MOVIES.lock() else {
            return;
        };
        let movies = movies.get_or_insert_with(Movies::default);
        if movies.original.as_deref() == Some(bytes) {
            return;
        }
        tracing::info!(
            "prompts: the title's icon movie handed over ({} bytes, {tag} at {address:#x})",
            bytes.len()
        );
        movies.original = Some(bytes.to_vec());
        movies.built = None;
        movies.refused = None;
    }

    fn serve(
        &self,
        name: &str,
        memory: &InMemory,
        read: &dyn Fn(usize, usize) -> Option<Box<[u8]>>,
    ) -> Option<&'static [u8]> {
        if !ON.load(Ordering::Acquire) {
            return None;
        }
        let groups = groups(BOUND.lock().ok()?.as_ref()?);
        let mut movies = MOVIES.lock().ok()?;
        let movies = movies.get_or_insert_with(Movies::default);
        let icon = *movies.names.entry(name.to_owned()).or_insert_with(|| {
            read(memory.address, memory.len).is_some_and(|bytes| is_icon_movie(&bytes))
        });
        if !icon {
            return None;
        }
        if let Some((built_with, movie)) = &movies.built
            && *built_with == groups
        {
            return Some(movie);
        }
        if movies.refused.as_ref() == Some(&groups) {
            return None;
        }
        // The title's own movie; else the one answered (a runtime's copy is an icon movie too).
        let source = match &movies.original {
            Some(original) => original.clone(),
            None => read(memory.address, memory.len)?.into_vec(),
        };
        match build(&source, &groups) {
            Ok(built) => {
                let movie: &'static [u8] = Box::leak(built.movie.into_boxed_slice());
                let exports = built.exports;
                tracing::info!(
                    "prompts: the framework's icon movie built for {name:?}: {} bytes, {} key caps, {} Xbox, {} PlayStation, {} grouped icons",
                    movie.len(),
                    exports.caps.iter().map(|w| w.count_ones()).sum::<u32>(),
                    exports.xbox.count_ones(),
                    exports.playstation.count_ones(),
                    exports.multi.count_ones()
                );
                publish_exports(&exports);
                movies.built = Some((groups, movie));
                refresh_table();
                Some(movie)
            }
            Err(refusal) => {
                tracing::warn!(
                    "prompts: the icon movie not built ({refusal:?}); the runtime's prompts stay"
                );
                movies.refused = Some(groups);
                None
            }
        }
    }

    fn lookup(&self, name: &[u8]) -> [Option<&'static [u8]>; 2] {
        if !name.starts_with(PROBE) && !name.starts_with(ICON_CLASS) {
            return [None, None];
        }
        if !ON.load(Ordering::Relaxed) || LIVE.load(Ordering::Acquire) == 0 {
            return [None, None];
        }
        let table = |situation: Situation, control: PadControl| {
            TABLE[situation.index()][control.index()].load(Ordering::Relaxed)
        };
        let now = Now {
            look: look(),
            situation: situation(),
            table: &table,
            exports: exports(),
        };
        choose::answer(&now, name)
    }
}

static HANDLER: Handler = Handler;

fn switch(name: &str) -> bool {
    crate::platform::settings::switch(name)
}

/// Places the hooks, when the switches ask for them, and starts following the bindings file
/// and the devices. Called once from attach, before the title runs; a refusal leaves the
/// runtime's prompts.
pub fn install(image: &Image) {
    let trace = switch(hooks::TRACE);
    let on = switch(crate::platform::settings::KEY_PROMPTS);
    if !on && !trace {
        tracing::info!("prompts: off (ROMEVI_KEY_PROMPTS=0); the runtime's prompts stay");
        return;
    }
    TRACE.store(trace, Ordering::Relaxed);
    // SAFETY: attach runs before any title thread, on the supported build.
    match unsafe { hooks::install(image, &HANDLER, trace) } {
        Ok(placed) => tracing::info!(
            "prompts: hook placed ({}{}){}",
            match placed.lookup {
                Entry::Title => "plain",
                Entry::NearJump(_) | Entry::AbsoluteJump(_) => "chained",
            },
            if placed.in_text { ", also in text" } else { "" },
            if on { "" } else { "; tracing only" }
        ),
        Err(refused) => {
            tracing::warn!("prompts: not placed, the runtime's prompts stay: {refused}");
            crate::platform::parts_off::add("ROME VI's key pictures");
            return;
        }
    }
    if !on {
        return;
    }
    if !crate::platform::host::runtime().settings.keys_known {
        tracing::info!("prompts: this runtime's own key pictures stay: they follow its keys");
        return;
    }
    let named = &crate::platform::host::runtime().settings.bindings;
    let Some(path) = crate::platform::settings::path(named) else {
        tracing::info!("prompts: no bindings file named ({named}); the runtime's prompts stay");
        return;
    };
    devices::start(pad_used);
    let spawned = std::thread::Builder::new()
        .name("romevi-prompts-bindings".into())
        .spawn(move || follow(&path));
    if let Err(error) = spawned {
        tracing::warn!("prompts: the bindings file is not followed: {error}");
    }
}

/// Reads the bindings file again and again; a text two reads agree on is applied.
fn follow(path: &std::path::Path) {
    let style = crate::platform::settings::text(&crate::platform::host::runtime().settings.prompts)
        .as_deref()
        .and_then(Shown::parse);
    let mut watch = Watch::new();
    loop {
        if let Some(Some(text)) = watch.step(watch::read(path)) {
            apply(&text, style);
        }
        std::thread::sleep(READ_EVERY);
    }
}

/// Applies a bindings file's `text`: the look it names (else `style`, else automatic), and the
/// keys. A file that is gone keeps the keys read last.
fn apply(text: &str, style: Option<Shown>) {
    let bindings = Bindings::parse(text);
    let shown = bindings.shown.or(style).unwrap_or_default();
    SHOWN.store(shown_u8(shown), Ordering::Relaxed);
    if let Ok(mut bound) = BOUND.lock() {
        *bound = Some(bindings);
    }
    refresh_table();
    let first = !ON.swap(true, Ordering::AcqRel);
    tracing::info!(
        "prompts: {} the bindings file; prompts show {shown:?}",
        if first {
            "read"
        } else {
            "followed a change of"
        }
    );
}

fn used(device: Device) {
    let before = DEVICE.swap(device.as_u8(), Ordering::Relaxed);
    if before != device.as_u8() && TRACE.load(Ordering::Relaxed) {
        tracing::info!("prompts trace: the device used last is now {device:?}");
    }
}

fn pad_used(device: Device) {
    used(device);
}

/// The pointer's last position, to tell a moved mouse.
static POINTER: AtomicU64 = AtomicU64::new(u64::MAX);
/// How far the pointer moves before the mouse counts as used, in pixels.
const POINTER_MOVES: i32 = 8;

/// The framework's input poll: a key or mouse button held, the wheel turned or the pointer
/// moved is the keyboard and mouse used.
pub fn keys_used(keys: &[u32], x: i32, y: i32, wheel: i32) {
    let held = keys.iter().any(|key| key & 0xFF != 0);
    let packed = (u64::from(x as u32) << 32) | u64::from(y as u32);
    let before = POINTER.swap(packed, Ordering::Relaxed);
    let moved = before != u64::MAX && {
        let (bx, by) = ((before >> 32) as u32 as i32, before as u32 as i32);
        (bx - x).abs() > POINTER_MOVES || (by - y).abs() > POINTER_MOVES
    };
    if held || wheel != 0 || moved {
        used(Device::Keys);
    }
}

/// The host's menus, map and weapon wheel, once a frame on the game's thread.
pub fn ui(bits: u32) {
    let before = UI.swap(bits, Ordering::Relaxed);
    if before != bits && TRACE.load(Ordering::Relaxed) {
        tracing::info!(
            "prompts trace: situation {:?} (ui bits {bits:#x})",
            situation()
        );
    }
}

/// The host's `native_ui` bits as last given to [`ui`].
pub fn native_ui() -> u32 {
    UI.load(Ordering::Relaxed)
}

/// What kind of vehicle a model is, asked once a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Road,
    Boat,
    Aircraft,
}

static KINDS: Mutex<Option<HashMap<u64, Kind>>> = Mutex::new(None);

/// The situation a ride gives: on foot without one, a passenger off the driver's seat.
fn riding(ride: Option<&Ride>, kind: impl FnOnce(u64) -> Kind) -> Situation {
    match ride {
        None => Situation::Foot,
        Some(ride) if ride.seat != DRIVER => Situation::Passenger,
        Some(ride) => match kind(ride.model) {
            Kind::Road => Situation::Driver,
            Kind::Boat => Situation::Boat,
            Kind::Aircraft => Situation::Pilot,
        },
    }
}

/// The player's vehicle and seat, once a frame on the game's thread, inside the script scope.
pub fn ride(game: &Game, ride: Option<&Ride>) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let kind = |model: u64| {
        let Ok(mut kinds) = KINDS.lock() else {
            return Kind::Road;
        };
        *kinds
            .get_or_insert_with(HashMap::new)
            .entry(model)
            .or_insert_with(|| {
                // As the natives gave it: a signed hash.
                let model = serde_json::json!(model as i64);
                let is = |name| game.bool(name, std::slice::from_ref(&model));
                if is("IS_THIS_MODEL_A_BOAT") {
                    Kind::Boat
                } else if is("IS_THIS_MODEL_A_HELI") || is("IS_THIS_MODEL_A_PLANE") {
                    Kind::Aircraft
                } else {
                    Kind::Road
                }
            })
    };
    let now = riding(ride, kind);
    let before = RIDING.swap(now.index() as u8, Ordering::Relaxed);
    if usize::from(before) != now.index() && TRACE.load(Ordering::Relaxed) {
        tracing::info!("prompts trace: situation {:?}", situation());
    }
}

#[cfg(test)]
mod tests {
    use romevi_prompts::bindings::Shown;
    use romevi_prompts::rules::Situation;
    use romevi_session::{DRIVER, Ride};

    use super::{Kind, riding, shown_of, shown_u8};

    fn ride(seat: i8) -> Ride {
        Ride {
            model: 7,
            seat,
            position: [0.0; 3],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
        }
    }

    #[test]
    fn a_ride_gives_the_situation_by_seat_and_kind() {
        let road = |_| Kind::Road;
        assert_eq!(riding(None, road), Situation::Foot);
        assert_eq!(riding(Some(&ride(0)), road), Situation::Passenger);
        assert_eq!(riding(Some(&ride(DRIVER)), road), Situation::Driver);
        assert_eq!(riding(Some(&ride(DRIVER)), |_| Kind::Boat), Situation::Boat);
        assert_eq!(
            riding(Some(&ride(DRIVER)), |_| Kind::Aircraft),
            Situation::Pilot
        );
    }

    #[test]
    fn the_look_survives_its_atomic() {
        for shown in [Shown::Auto, Shown::Keys, Shown::Xbox, Shown::PlayStation] {
            assert_eq!(shown_of(shown_u8(shown)), shown);
        }
    }
}

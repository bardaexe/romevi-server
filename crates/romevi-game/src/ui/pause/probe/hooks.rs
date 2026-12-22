// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/pause_tab.rs` and `mods/sixm/src/online/native_settings.rs`
// (where the menu is hooked and what each hook reads). Changed by the ROME VI contributors, 2026:
// the hooks only note what passes, in a fixed ring, and every one of them goes on into the game's
// own function with what it was given.

//! The probe's hooks. Each notes what passes and goes on into the game's own function. None
//! allocates, locks or logs.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use super::super::code::{
    ACCEPT_EVENT, ADD_TAB, ATTACH, BUILD_TAB, CONTAINER, COUNT_ROWS, Detour, FIND_TEXT,
    FOCUS_GAINED, FOCUS_LOST, GAUGE_CLASSES, MODEL_TAB, OPEN_SCREEN, PLAIN_TEXT_CLASS,
    POPULATE_TABS, PUSH_EVENT, REFERENCE_VALUE, ROUTE, ROW_REFERENCE, RUN_BUTTON, SCREEN_ARGUMENT,
    SEND, SWITCH_CLASS, TAB_TEMPLATE,
};
use super::super::detour::{self, Next};
use super::super::ring::Ring;
use super::super::texts::{FindText, answer_tables};
use super::super::{apps, rows, tree};
use super::notes::{self, CALLERS, NEVER, Note, RAW_WORDS};
use super::{setting, steps};
use crate::image::Image;

/// The records kept until the tick reads them: a page's whole tree fits.
const KEPT: usize = 4096;
/// The label of the Settings entry, by which the pause menu's first list is known.
const SETTINGS_LABEL: u32 = 0x2226_FB22;
/// The fewest entries of that list.
const LIST_ENTRIES: u32 = 5;
/// The most pages whose widgets are told, and the most input events other than accept.
const MOST_PAGES: u32 = 16;
const MOST_INPUTS: u32 = 300;
/// How many bytes of each entry of the list are told raw.
const RAW_BYTES: u64 = 0x1B0;
/// The containers whose makers are remembered.
const MAKERS: usize = 4096;
/// The texts told, each once, and the places tried for one before it is given up.
const TEXTS_TOLD: usize = 4096;
const TRIES: usize = 16;

static NOTES: Ring<KEPT> = Ring::new();
/// Whether the pause menu or Settings is up, as the last tick saw it.
static WATCHING: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<Instant> = OnceLock::new();
/// When the accept button last reached the menu, in milliseconds from [`STARTED`] plus one.
static ACCEPTED: AtomicU64 = AtomicU64::new(0);
static PAGES: AtomicU32 = AtomicU32::new(0);
static INPUTS: AtomicU32 = AtomicU32::new(0);
/// The `only` step keeps the game's tabs out of the opening going on.
static ONLY_OURS: AtomicBool = AtomicBool::new(false);
/// The kinds of rows whose reference was told, a bit each.
static REFERENCES: AtomicU32 = AtomicU32::new(0);
static TOLD: [AtomicU32; TEXTS_TOLD] = [const { AtomicU32::new(0) }; TEXTS_TOLD];

/// Who made a container: its address, then the callers.
struct Made {
    at: AtomicU64,
    callers: [AtomicU64; CALLERS],
}
static MADE: [Made; MAKERS] = [const {
    Made {
        at: AtomicU64::new(0),
        callers: [const { AtomicU64::new(0) }; CALLERS],
    }
}; MAKERS];
static MADE_COUNT: AtomicU64 = AtomicU64::new(0);

static NEXT_ATTACH: Next = Next::new();
static NEXT_SEND: Next = Next::new();
static NEXT_ROUTE: Next = Next::new();
static NEXT_CONTAINER: Next = Next::new();
static NEXT_OPEN: Next = Next::new();
static NEXT_EVENT: Next = Next::new();
static NEXT_TABS: Next = Next::new();
static NEXT_ADD_TAB: Next = Next::new();
static NEXT_BUILD: Next = Next::new();
static NEXT_COUNT: Next = Next::new();
static NEXT_BUTTON: Next = Next::new();
static NEXT_TEXT: Next = Next::new();

/// Put every hook in, or say which could not be.
///
/// # Safety
/// While the runtime attaches the framework, before any game thread runs; the build was checked.
pub(super) unsafe fn install(image: &Image) -> Result<(), String> {
    STARTED.get_or_init(Instant::now);
    let hooks: [(&Detour, usize, &Next); 12] = [
        (&ATTACH, attach as *const () as usize, &NEXT_ATTACH),
        (&SEND, send as *const () as usize, &NEXT_SEND),
        (&ROUTE, route as *const () as usize, &NEXT_ROUTE),
        (&CONTAINER, container as *const () as usize, &NEXT_CONTAINER),
        (&OPEN_SCREEN, open_screen as *const () as usize, &NEXT_OPEN),
        (&PUSH_EVENT, push_event as *const () as usize, &NEXT_EVENT),
        (&POPULATE_TABS, tabs as *const () as usize, &NEXT_TABS),
        (&ADD_TAB, add_tab as *const () as usize, &NEXT_ADD_TAB),
        (&BUILD_TAB, build_tab as *const () as usize, &NEXT_BUILD),
        (&COUNT_ROWS, count_rows as *const () as usize, &NEXT_COUNT),
        (&RUN_BUTTON, run_button as *const () as usize, &NEXT_BUTTON),
        (&FIND_TEXT, find as *const () as usize, &NEXT_TEXT),
    ];
    for (detour, replacement, next) in hooks {
        // SAFETY: the caller's promise; each replacement has its function's arguments and result.
        unsafe { detour::install(image, detour, replacement, next) }?;
    }
    Ok(())
}

/// Whether a menu is up now, for the hooks that would else run all the time.
pub(super) fn watch(shown: bool) {
    WATCHING.store(shown, Ordering::Relaxed);
}

/// The lines for what was noted since the last call.
pub(super) fn lines(image: &Image) -> Vec<String> {
    let mut lines = Vec::new();
    let lost = NOTES.drain(|record| {
        lines.push(notes::line(image, image.at(0), image.size, &record));
    });
    if lost > 0 {
        lines.push(format!("{lost} notes were lost"));
    }
    lines
}

/// What goes on into the game's own text lookup, once it is hooked.
pub(super) fn find_text() -> Option<FindText> {
    let address = NEXT_TEXT.address();
    // SAFETY: set by the install to what runs the game's lookup, which has this signature.
    (address != 0).then(|| unsafe { std::mem::transmute::<usize, FindText>(address) })
}

pub(super) fn note(note: Note) {
    NOTES.push(note.record());
}

/// The game, once the probe is installed.
fn game() -> Option<&'static Image> {
    setting().and_then(|_| Image::get())
}

fn milliseconds() -> u64 {
    STARTED
        .get()
        .map_or(0, |started| started.elapsed().as_millis() as u64)
}

fn since_accept() -> u64 {
    match ACCEPTED.load(Ordering::Relaxed) {
        0 => NEVER,
        accepted => (milliseconds() + 1).saturating_sub(accepted),
    }
}

/// The class of the object at `object`, from the image base; 0 when it cannot be read.
fn class_of(image: &Image, object: u64) -> u64 {
    image
        .read_u64(object)
        .and_then(|table| table.checked_sub(image.at(0)))
        .unwrap_or(0)
}

// --- The hooks -----------------------------------------------------------------------------------

unsafe extern "C" fn attach(node: u64, root: u64, first: u64) -> u64 {
    if let Some(image) = game() {
        tell_page(image, root);
    }
    // SAFETY: set before the hook was in; the game's own arguments.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64, u64) -> u64 =
            std::mem::transmute(NEXT_ATTACH.address());
        next(node, root, first)
    }
}

/// Note the widgets of the page at `root`, when the pause menu is up or the page has its
/// Settings entry.
fn tell_page(image: &Image, root: u64) {
    let base = image.at(0);
    let phase = apps::phase(image, apps::PAUSE_MENU).unwrap_or(0);
    let list = first_list(image, base, root);
    if (phase == apps::PHASE_IDLE && list.is_none())
        || PAGES.fetch_add(1, Ordering::Relaxed) >= MOST_PAGES
    {
        return;
    }
    note(Note::Page {
        root,
        phase: phase.into(),
    });
    tree::walk(image, base, root, &mut |widget| {
        note(Note::Widget {
            at: widget.at,
            depth: widget.depth as u64,
            index: widget.index.into(),
            class: widget.class,
            name: widget.name.into(),
            list_id: widget.list_id.into(),
            children: widget.children.into(),
            label: widget.label.into(),
        });
        let entry = list == Some(widget.parent);
        if entry {
            tell_raw(image, widget.at);
        }
        if entry || list == Some(widget.at) {
            tell_maker(widget.at);
        }
    });
}

/// The container of the pause menu's first list under `root`: the nearest one above the Settings
/// label that holds as many as the list does.
fn first_list(image: &Image, base: u64, root: u64) -> Option<u64> {
    let mut above = [(0, 0); tree::DEEPEST];
    let mut list = None;
    tree::walk(image, base, root, &mut |widget| {
        above[widget.depth] = (widget.at, widget.children);
        if list.is_none() && widget.label == SETTINGS_LABEL {
            list = above[..widget.depth]
                .iter()
                .rev()
                .find(|(_, children)| *children >= LIST_ENTRIES)
                .map(|(at, _)| *at);
        }
    });
    list
}

fn tell_raw(image: &Image, at: u64) {
    const PIECE: usize = RAW_WORDS * size_of::<u64>();
    for offset in (0..RAW_BYTES).step_by(PIECE) {
        let words = std::array::from_fn(|index| {
            image
                .read_u64(at + offset + (index * size_of::<u64>()) as u64)
                .unwrap_or(0)
        });
        note(Note::Raw { at, offset, words });
    }
}

/// Note who made the container at `at`: the newest making remembered for that address.
fn tell_maker(at: u64) {
    let count = MADE_COUNT.load(Ordering::Acquire);
    let kept = count.min(MAKERS as u64);
    let made = (1..=kept)
        .map(|back| &MADE[((count - back) % MAKERS as u64) as usize])
        .find(|made| made.at.load(Ordering::Acquire) == at);
    if let Some(made) = made {
        let callers = std::array::from_fn(|index| made.callers[index].load(Ordering::Relaxed));
        note(Note::Built { at, callers });
    }
}

unsafe extern "C" fn container(widget: u64, second: u64, third: u64, fourth: u64) -> u64 {
    if let Some(image) = game() {
        let number = MADE_COUNT.fetch_add(1, Ordering::AcqRel);
        let made = &MADE[(number % MAKERS as u64) as usize];
        made.at.store(0, Ordering::Release);
        for (place, caller) in made.callers.iter().zip(os::callers()) {
            place.store(caller.saturating_sub(image.at(0)), Ordering::Relaxed);
        }
        made.at.store(widget, Ordering::Release);
    }
    // SAFETY: as in `attach`; the registers it may read are passed on as they came.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64, u64, u64) -> u64 =
            std::mem::transmute(NEXT_CONTAINER.address());
        next(widget, second, third, fourth)
    }
}

unsafe extern "C" fn send(widget: u64, message: u64) -> u64 {
    if WATCHING.load(Ordering::Relaxed)
        && let Some(image) = game()
    {
        let class = class_of(image, message);
        if class == FOCUS_GAINED || class == FOCUS_LOST {
            let ours = tree::label(image, image.at(0), widget, |label| {
                steps::TEXTS.index(label).is_some()
            });
            note(Note::Focus {
                gained: (class == FOCUS_GAINED).into(),
                at: widget,
                class: class_of(image, widget),
                label: ours.unwrap_or(0).into(),
            });
        }
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u64 = std::mem::transmute(NEXT_SEND.address());
        next(widget, message)
    }
}

unsafe extern "C" fn route(router: u64, event: u64) -> u32 {
    if let Some(image) = game() {
        let class = class_of(image, event);
        let since = since_accept();
        if class == ACCEPT_EVENT {
            ACCEPTED.store(milliseconds() + 1, Ordering::Relaxed);
            note(Note::Accept { since });
        } else if WATCHING.load(Ordering::Relaxed)
            && INPUTS.fetch_add(1, Ordering::Relaxed) < MOST_INPUTS
        {
            note(Note::Input { class, since });
        }
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u32 = std::mem::transmute(NEXT_ROUTE.address());
        next(router, event)
    }
}

unsafe extern "C" fn open_screen(
    manager: u64,
    screen: u32,
    source: u32,
    arguments: u64,
    flag: u8,
) -> u32 {
    if let Some(image) = game() {
        let argument = image.read_u32(arguments + SCREEN_ARGUMENT as u64);
        note(Note::Open {
            screen: screen.into(),
            source: source.into(),
            argument: argument.unwrap_or(0).into(),
            flag: flag.into(),
            since: since_accept(),
        });
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u32, u32, u64, u8) -> u32 =
            std::mem::transmute(NEXT_OPEN.address());
        next(manager, screen, source, arguments, flag)
    }
}

unsafe extern "C" fn push_event(queue: u64, channel: u32, record: u64) -> u64 {
    if WATCHING.load(Ordering::Relaxed)
        && let Some(image) = game()
    {
        // An event is its type, an index and a hash.
        let field = |index: usize| {
            let at = record + (index * size_of::<u32>()) as u64;
            u64::from(image.read_u32(at).unwrap_or(0))
        };
        note(Note::Event {
            channel: channel.into(),
            kind: field(0),
            index: field(1),
            hash: field(2),
            since: since_accept(),
        });
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u32, u64) -> u64 =
            std::mem::transmute(NEXT_EVENT.address());
        next(queue, channel, record)
    }
}

unsafe extern "C" fn tabs(page: u64) -> u64 {
    let only = setting().is_some_and(steps::opening);
    ONLY_OURS.store(only, Ordering::Relaxed);
    // SAFETY: as in `attach`.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64) -> u64 = std::mem::transmute(NEXT_TABS.address());
        next(page)
    };
    let tab = steps::tab();
    if setting().is_some_and(|setting| setting.tab) && tab != 0 {
        let (label, help) = steps::tab_words();
        // SAFETY: goes on into the game's own function, on its thread, with the page whose tabs
        // it just made.
        unsafe { add_tab(page, &tab, label, help, TAB_TEMPLATE) };
    }
    answer
}

unsafe extern "C" fn add_tab(page: u64, id: *const u32, label: u32, help: u32, template: u32) {
    let tab = game()
        .and_then(|image| image.read_u32(id as u64))
        .unwrap_or(0);
    let kept_out = ONLY_OURS.load(Ordering::Relaxed) && tab != steps::tab();
    note(Note::Tab {
        id: tab.into(),
        label: label.into(),
        help: help.into(),
        template: template.into(),
        kept_out: kept_out.into(),
    });
    if kept_out {
        return;
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, *const u32, u32, u32, u32) =
            std::mem::transmute(NEXT_ADD_TAB.address());
        next(page, id, label, help, template);
    }
}

unsafe extern "C" fn build_tab(model: u64, tab: u64) -> u64 {
    let image = game();
    let before = image.and_then(rows::Pool::now);
    // SAFETY: as in `attach`.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u64 = std::mem::transmute(NEXT_BUILD.address());
        next(model, tab)
    };
    if let Some(image) = image {
        let id = image.read_u32(model + MODEL_TAB).unwrap_or(0);
        let (sections, count) = rows::each(image, model, &mut |_, row| {
            tell_reference(image, id, row);
        });
        let after = rows::Pool::now(image);
        let used = |pool: Option<rows::Pool>| pool.map_or(NEVER, |pool| pool.used.into());
        note(Note::TabBuilt {
            id: id.into(),
            sections: sections.into(),
            rows: count.into(),
            before: used(before),
            after: used(after),
            capacity: after.map_or(0, |pool| pool.capacity.into()),
        });
    }
    answer
}

/// Note the reference of a switch or a gauge, for the first row of each class.
fn tell_reference(image: &Image, tab: u32, row: u64) {
    let class = class_of(image, row);
    let kind = match GAUGE_CLASSES.iter().position(|gauge| *gauge == class) {
        Some(gauge) => gauge as u32 + 1,
        None if class == SWITCH_CLASS => 0,
        None => return,
    };
    if REFERENCES.fetch_or(1 << kind, Ordering::Relaxed) & (1 << kind) != 0 {
        return;
    }
    let words: [u64; 3] = std::array::from_fn(|index| {
        let at = row + ROW_REFERENCE + (index * size_of::<u64>()) as u64;
        image.read_u64(at).unwrap_or(0)
    });
    let value = words[REFERENCE_VALUE / size_of::<u64>()];
    note(Note::Reference {
        gauge: kind.into(),
        tab: tab.into(),
        words,
        value: image.read_u32(value).unwrap_or(0).into(),
    });
}

unsafe extern "C" fn count_rows(model: u64, count: u64) -> i32 {
    if let Some(image) = game() {
        let ours = steps::tab();
        if ours != 0 && image.read_u32(model + MODEL_TAB) == Some(ours) {
            // SAFETY: inside the game's own count of this tab's rows, on its thread; the build
            // was checked and the button's table made at the install.
            unsafe { steps::fill(image, model) };
        }
    }
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> i32 = std::mem::transmute(NEXT_COUNT.address());
        next(model, count)
    }
}

unsafe extern "C" fn run_button(id: u64) -> u64 {
    note(Note::Button {
        id: u64::from(id as u32),
        since: since_accept(),
    });
    // SAFETY: as in `attach`.
    unsafe {
        let next: unsafe extern "C" fn(u64) -> u64 = std::mem::transmute(NEXT_BUTTON.address());
        next(id)
    }
}

unsafe extern "C" fn find(table: *mut u64, hash: u32, exact: u8, found: *mut u64) -> usize {
    if let Some(entry) = steps::TEXTS.entry(hash) {
        // SAFETY: what the game handed its lookup.
        unsafe { answer_tables(table, found) };
        tell_text(hash, entry as u64);
        return entry;
    }
    // SAFETY: as in `attach`.
    let entry = unsafe {
        let next: FindText = std::mem::transmute(NEXT_TEXT.address());
        next(table, hash, exact, found)
    };
    tell_text(hash, entry as u64);
    entry
}

/// Note a text looked up while a menu is up, each hash once.
fn tell_text(hash: u32, entry: u64) {
    if !WATCHING.load(Ordering::Relaxed) || entry == 0 {
        return;
    }
    let Some(image) = game() else { return };
    let first = hash as usize % TEXTS_TOLD;
    for place in (0..TRIES).map(|step| &TOLD[(first + step) % TEXTS_TOLD]) {
        match place.compare_exchange(0, hash, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => {
                let plain = class_of(image, entry) == PLAIN_TEXT_CLASS;
                let words = image
                    .read_u64(entry + size_of::<u64>() as u64)
                    .filter(|_| plain)
                    .unwrap_or(0);
                note(Note::Text {
                    hash: hash.into(),
                    words,
                });
                return;
            }
            Err(there) if there == hash => return,
            Err(_) => {}
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::CALLERS;
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RtlCaptureStackBackTrace(
            skip: u32,
            capture: u32,
            trace: *mut *mut c_void,
            hash: *mut u32,
        ) -> u16;
    }

    /// Our own frames above the game's: this function, and the hook.
    const OURS: u32 = 2;

    /// The return addresses above the hook that calls this, nearest first; 0 past the last.
    #[inline(never)]
    pub(super) fn callers() -> [u64; CALLERS] {
        let mut trace = [std::ptr::null_mut(); CALLERS];
        // SAFETY: room for as many addresses as asked for; the hash is not wanted.
        unsafe {
            RtlCaptureStackBackTrace(
                OURS,
                CALLERS as u32,
                trace.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        trace.map(|address| address as u64)
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn callers() -> [u64; super::CALLERS] {
        [0; super::CALLERS]
    }
}

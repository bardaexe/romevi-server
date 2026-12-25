// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` and `mods/sixm/src/online/pause_tab.rs`
// (tabs added after the game's, rows made as a tab is filled, the open tab built again, the
// accept event, a changed value known by its address). Changed by the ROME VI contributors, 2026:
// the focused row is the one the game's own page keeps, what a tab shows is read from a model of
// numbers the framework's tick writes, the hooks only leave events in a fixed ring, the page is
// the one the game itself names, and the rows' pool is watched for rows that do not come back.

//! Our tabs in the game's Settings screen.
//!
//! The framework's tick writes what each tab shows ([`write`]) and which tabs there are
//! ([`show`]); the hooks, on the game's UI thread, add the tabs, fill them, and note which row the
//! player pressed or set ([`events`]).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use super::code::{
    self, ACCEPT_EVENT, ADD_TAB, ATTACH, COUNT_ROWS, Detour, FIND_TEXT, MODEL_TAB, PAGE_OPEN_TAB,
    PAGE_TAB_ARRAY, POPULATE_TABS, REFRESH_TAB, ROUTE, SEND, SETTINGS_PAGE, TAB_ID, TAB_TEMPLATE,
    VALUE_CHANGED,
};
use super::detour::{self, Next};
use super::memory::Memory;
use super::model::{self, Form, Named, ROWS, SECTIONS};
use super::references;
use super::ring::{Ring, WORDS};
use super::rows::{self, Fill, Pool, Words};
use super::texts::{FindText, answer_tables};
use super::{apps, entries, focus, game_entry};
use crate::image::Image;

pub use super::model::show;

/// What the player did in one of our tabs. `version` is the one they saw ([`write`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The accept button reached the menu with this button focused.
    Pressed {
        tab: usize,
        row: usize,
        version: u32,
    },
    /// The game's own switch or gauge now has this value: 0 or 1, or 0 to 10.
    Set {
        tab: usize,
        row: usize,
        version: u32,
        value: u8,
    },
    /// The accept button reached the menu in one of our tabs, but not on a button: for the log.
    NoButton { tab: usize },
    /// The menu heard an input of this class (its virtual table, from the image base) in one of our
    /// tabs, the first time: for the log.
    Input { class: u64 },
}

/// The events kept until the tick reads them.
const KEPT: usize = 64;
/// The kinds of an event in the ring.
const PRESSED: u64 = 1;
const SET: u64 = 2;
const NO_BUTTON: u64 = 3;
const INPUT: u64 = 4;

static EVENTS: Ring<KEPT> = Ring::new();
/// The hooks are in: until then they pass everything on.
static IN: AtomicBool = AtomicBool::new(false);
/// The classes of the inputs already noted ([`Event::Input`]), 0 for a free place.
static INPUTS: [AtomicU64; KNOWN_INPUTS] = [const { AtomicU64::new(0) }; KNOWN_INPUTS];
/// How many classes of inputs are noted at most.
const KNOWN_INPUTS: usize = 12;
/// The open tab is to be built again, when it is ours and changed.
static REBUILD: AtomicBool = AtomicBool::new(false);
/// Rows of ours did not come back to the pool: none is made any more.
static LEAKING: AtomicBool = AtomicBool::new(false);
/// The rows in use beside a tab's own, as first seen, plus one (0: not seen yet).
static OTHERS: AtomicU32 = AtomicU32::new(0);
/// How many more of them mean that rows are lost.
const MOST_LOST: u32 = 16;

static NEXT_ATTACH: Next = Next::new();
static NEXT_TABS: Next = Next::new();
static NEXT_COUNT: Next = Next::new();
static NEXT_SEND: Next = Next::new();
static NEXT_ROUTE: Next = Next::new();
static NEXT_VALUE: Next = Next::new();
static NEXT_TEXT: Next = Next::new();

/// Put the hooks in. `Err` says why there are none: the menu is then the game's alone.
///
/// # Safety
/// While the runtime attaches the framework, before any game thread runs.
pub unsafe fn install(image: &Image) -> Result<(), String> {
    // The list menu checks the text lookup's bytes too: before they are replaced.
    crate::ui::list_menu::supported(image);
    if !code::supported(image) {
        return Err("this game's pause menu is not where it is expected".into());
    }
    if !rows::prepare(image) {
        return Err("the button row's class cannot be read".into());
    }
    let hooks: [(&Detour, usize, &Next); 7] = [
        (&ATTACH, attach as *const () as usize, &NEXT_ATTACH),
        (&POPULATE_TABS, tabs as *const () as usize, &NEXT_TABS),
        (&COUNT_ROWS, count_rows as *const () as usize, &NEXT_COUNT),
        (&SEND, send as *const () as usize, &NEXT_SEND),
        (&ROUTE, route as *const () as usize, &NEXT_ROUTE),
        (&VALUE_CHANGED, changed as *const () as usize, &NEXT_VALUE),
        (&FIND_TEXT, find as *const () as usize, &NEXT_TEXT),
    ];
    for (detour, replacement, next) in hooks {
        // SAFETY: the caller's promise; the bytes were checked, and each replacement has its
        // function's arguments and result.
        unsafe { detour::install(image, detour, replacement, next) }?;
    }
    IN.store(true, Ordering::Release);
    Ok(())
}

/// Whether tabs of ours can be shown.
pub fn supported() -> bool {
    IN.load(Ordering::Acquire)
}

// --- The tick's side -----------------------------------------------------------------------------

/// Whether our texts have hashes, looking for free ones when they have none yet.
///
/// # Safety
/// On the framework's script thread, inside its scope; [`supported`] said yes.
pub unsafe fn ready(image: &Image) -> bool {
    if model::TEXTS.ready() {
        return true;
    }
    let address = NEXT_TEXT.address();
    if address == 0 {
        return false;
    }
    // SAFETY: what goes on into the game's lookup, which has this signature.
    let find: FindText = unsafe { std::mem::transmute(address) };
    // SAFETY: the caller's promise.
    unsafe { model::TEXTS.find_range(image, find) }
}

/// Which of the game's own rows ours can be made as now: a switch, a gauge. The game has to have
/// made one of its own first.
pub fn forms() -> (bool, bool) {
    (
        references::switch().is_some(),
        references::gauge().is_some(),
    )
}

/// Write what `tab` shows: the version it has from now on.
pub fn write(tab: usize, view: &model::View) -> u32 {
    let scale = references::scale();
    model::write(tab, view, |form, value| match (form, scale) {
        (Form::Gauge, Some(scale)) => scale.bytes(value),
        _ => value.into(),
    })
}

/// Have the open tab built again, if it is ours and changed: done on the game's UI thread at the
/// next message or input of the menu.
pub fn rebuild() {
    REBUILD.store(true, Ordering::Release);
}

/// What the player did since the last call, oldest first.
pub fn events() -> Vec<Event> {
    let mut events = Vec::new();
    EVENTS.drain(|record| {
        let [kind, tab, row, version, value, ..] = record;
        let (tab, row, version) = (tab as usize, row as usize, version as u32);
        match kind {
            PRESSED => events.push(Event::Pressed { tab, row, version }),
            SET => events.push(Event::Set {
                tab,
                row,
                version,
                value: value as u8,
            }),
            NO_BUTTON => events.push(Event::NoButton { tab }),
            // Its class is where the others' tab is.
            INPUT => events.push(Event::Input { class: tab as u64 }),
            _ => {}
        }
    });
    events
}

/// Where the player is in the Settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// It is not there.
    Closed,
    /// It is there, under another screen of the game.
    Covered,
    /// It is on screen, on a tab of the game's own.
    Game,
    /// On one of ours.
    Ours(usize),
}

/// What of the Settings screen is up now.
pub fn screen(image: &Image) -> Screen {
    match (page(image), apps::phase(image, apps::SETTINGS)) {
        (None, _) => Screen::Closed,
        (Some(_), Some(apps::PHASE_IDLE)) => Screen::Covered,
        (Some(page), _) => match open_tab(image, page) {
            Some(tab) => Screen::Ours(tab),
            None => Screen::Game,
        },
    }
}

/// The button of ours the player is on, for a press that reached the framework another way than the
/// menu's own.
pub fn focused(image: &Image) -> Option<Event> {
    let Screen::Ours(tab) = screen(image) else {
        return None;
    };
    pressed(tab, focused_row(image, page(image)?, tab)?)
}

/// The row of our `tab` the player is on, in the Settings page at `page`.
fn focused_row(memory: &impl Memory, page: u64, tab: usize) -> Option<usize> {
    match model::named(focus::label(memory, page)?) {
        Some(Named::RowLabel(of, row)) if of == tab => Some(row),
        _ => None,
    }
}

/// The press of a row, when it is a button that can be pressed.
fn pressed(tab: usize, row: usize) -> Option<Event> {
    let rows = model::rows(tab)?;
    let shape = rows.shapes[..rows.count].get(row)?;
    (shape.form == Form::Button && !shape.greyed).then(|| Event::Pressed {
        tab,
        row,
        version: model::seen(tab),
    })
}

// --- Reading the game's page ---------------------------------------------------------------------

/// The Settings page, while there is one.
fn page(image: &Image) -> Option<u64> {
    image.pointer(image.at(SETTINGS_PAGE))
}

/// The tab of ours that `page` has open.
fn open_tab(memory: &impl Memory, page: u64) -> Option<usize> {
    /// The most tabs a page is believed to have: the game's nine and ours.
    const MOST_TABS: u32 = 64;
    let number = memory
        .u32(page + PAGE_OPEN_TAB)
        .filter(|&number| number < MOST_TABS)?;
    let tabs = memory.pointer(page + PAGE_TAB_ARRAY)?;
    let tab = memory.pointer(tabs + u64::from(number) * size_of::<u64>() as u64)?;
    model::tab(memory.u32(tab + TAB_ID)?)
}

fn note(event: Event) {
    let mut record = [0; WORDS];
    match event {
        Event::Pressed { tab, row, version } => {
            record[..4].copy_from_slice(&[PRESSED, tab as u64, row as u64, version.into()]);
        }
        Event::Set {
            tab,
            row,
            version,
            value,
        } => record[..5].copy_from_slice(&[
            SET,
            tab as u64,
            row as u64,
            version.into(),
            value.into(),
        ]),
        Event::NoButton { tab } => record[..2].copy_from_slice(&[NO_BUTTON, tab as u64]),
        Event::Input { class } => record[..2].copy_from_slice(&[INPUT, class]),
    }
    EVENTS.push(record);
}

/// The game, once the hooks are in and our texts have hashes: before that none of our tabs is
/// there.
fn game() -> Option<&'static Image> {
    (IN.load(Ordering::Acquire) && model::TEXTS.ready())
        .then(Image::get)
        .flatten()
}

// --- The hooks -----------------------------------------------------------------------------------

/// The game made its tabs: ours come after them.
unsafe extern "C" fn tabs(page: u64) -> u64 {
    // SAFETY: set before the hook was in; the game's own argument.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64) -> u64 = std::mem::transmute(NEXT_TABS.address());
        next(page)
    };
    let Some(image) = game().filter(|_| !LEAKING.load(Ordering::Relaxed)) else {
        return answer;
    };
    // SAFETY: the game's own function, checked by its bytes: it copies the id and makes a tab the
    // page owns.
    let add: unsafe extern "C" fn(u64, *const u32, u32, u32, u32) =
        unsafe { std::mem::transmute(image.at(ADD_TAB.code.rva) as usize) };
    for tab in model::order() {
        let id = model::id(tab);
        // SAFETY: as above, on the game's thread, with the page whose tabs it just made.
        unsafe { add(page, &id, id, model::help(tab), TAB_TEMPLATE) };
    }
    answer
}

/// The game filled a tab and counts its rows: ours are made first, and the game's give the
/// references ours are made from.
unsafe extern "C" fn count_rows(model: u64, count: u64) -> i32 {
    let image = game();
    let ours = image
        .and_then(|image| image.read_u32(model + MODEL_TAB))
        .and_then(model::tab);
    if let (Some(image), Some(tab)) = (image, ours) {
        // SAFETY: inside the game's own count of this tab's rows, on its thread; the build was
        // checked and the button's table made at the install.
        unsafe { fill(image, model, tab) };
    }
    // SAFETY: as in `tabs`.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> i32 = std::mem::transmute(NEXT_COUNT.address());
        next(model, count)
    };
    if let (Some(image), None) = (image, ours)
        && !references::complete()
    {
        rows::each(image, model, &mut |_, row| {
            references::look(image, image.at(0), row);
        });
    }
    answer
}

/// Make the rows of `tab`.
///
/// # Safety
/// As [`Fill::new`].
unsafe fn fill(image: &Image, model: u64, tab: usize) {
    let Some(shown) = model::rows(tab) else {
        return;
    };
    // SAFETY: the caller's promise.
    let fill = unsafe { Fill::new(image, model) };
    let mut sections = [None; SECTIONS];
    for (row, shape) in shown.shapes[..shown.count].iter().enumerate() {
        let Some(place) = sections.get_mut(shape.section) else {
            continue;
        };
        if place.is_none() {
            let order = (SECTIONS - shape.section) as u32;
            *place = fill.section(model::heading(tab, shape.section), order);
        }
        let Some(section) = *place else { continue };
        let (label, help) = model::words(tab, row);
        let words = Words {
            label,
            help: if shape.help { help } else { 0 },
            order: (ROWS - row) as u32,
        };
        let reference = match shape.form {
            Form::Switch => references::switch(),
            Form::Gauge => references::gauge(),
            Form::Line | Form::Button => None,
        };
        let made = match (shape.form, reference) {
            (Form::Button, _) => fill.button(section, words, shape.greyed),
            (_, Some(reference)) => {
                fill.setting(section, words, &reference, model::value_place(tab, row))
            }
            _ => fill.line(section, words),
        };
        if !made {
            break;
        }
    }
    model::filled(tab, shown.version);
    watch_pool(image, model);
}

/// After a tab of ours was made: the rows in use beside its own should stay as many as they were.
fn watch_pool(image: &Image, model: u64) {
    let (_, mine) = rows::each(image, model, &mut |_, _| ());
    let Some(pool) = Pool::now(image) else { return };
    let others = pool.used.saturating_sub(mine);
    let first = OTHERS
        .compare_exchange(0, others + 1, Ordering::Relaxed, Ordering::Relaxed)
        .map_or_else(|seen| seen - 1, |_| others);
    if others > first + MOST_LOST {
        LEAKING.store(true, Ordering::Relaxed);
    }
}

/// Whether tabs of ours were given up, for the log: rows did not come back to the game's pool.
pub fn given_up() -> bool {
    LEAKING.load(Ordering::Relaxed)
}

/// A message for a widget: the game's own, after which a tab that waits for it is built again.
unsafe extern "C" fn send(widget: u64, message: u64) -> u64 {
    // SAFETY: as in `tabs`.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u64 = std::mem::transmute(NEXT_SEND.address());
        next(widget, message)
    };
    build_again();
    answer
}

/// Build the open tab again when that was asked for: here, on the game's UI thread, after what it
/// was doing.
fn build_again() {
    if !REBUILD.load(Ordering::Acquire) || !REBUILD.swap(false, Ordering::AcqRel) {
        return;
    }
    let Some(image) = game().filter(|_| !LEAKING.load(Ordering::Relaxed)) else {
        return;
    };
    let Some(page) = page(image) else { return };
    if apps::phase(image, apps::SETTINGS) != Some(apps::PHASE_SHOWN)
        || !open_tab(image, page).is_some_and(model::changed)
    {
        return;
    }
    // SAFETY: the game's own function, checked by its bytes, on its UI thread, with the page the
    // game itself names now.
    unsafe {
        let refresh: unsafe extern "C" fn(u64) =
            std::mem::transmute(image.at(REFRESH_TAB.rva) as usize);
        refresh(page);
    }
}

/// An input event for the menu: accept on a button of ours is ours.
unsafe extern "C" fn route(router: u64, event: u64) -> u32 {
    if let Some(image) = game()
        && page(image).is_some()
        && heard(image, event)
    {
        return 1;
    }
    // SAFETY: as in `tabs`.
    let answer = unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u32 = std::mem::transmute(NEXT_ROUTE.address());
        next(router, event)
    };
    build_again();
    answer
}

/// Note an input of the menu that is for one of our tabs. True when it is ours alone: accept on a
/// button.
fn heard(image: &Image, event: u64) -> bool {
    let class = image
        .read_u64(event)
        .and_then(|table| table.checked_sub(image.at(0)));
    let Some(class) = class else { return false };
    let accept = class == ACCEPT_EVENT;
    if !accept && known_input(&INPUTS, class) {
        return false;
    }
    let Screen::Ours(tab) = screen(image) else {
        return false;
    };
    if accept {
        let press = focused(image);
        note(press.unwrap_or(Event::NoButton { tab }));
        return press.is_some();
    }
    if keep_input(&INPUTS, class) {
        note(Event::Input { class });
    }
    false
}

/// Whether an input of this class needs no note: it has one, or there is no place for another.
fn known_input(kept: &[AtomicU64], class: u64) -> bool {
    kept.iter()
        .map(|place| place.load(Ordering::Relaxed))
        .take_while(|&held| held != 0)
        .any(|held| held == class)
        || kept
            .last()
            .is_none_or(|place| place.load(Ordering::Relaxed) != 0)
}

/// Keep `class` in the first free place: whether it found one.
fn keep_input(kept: &[AtomicU64], class: u64) -> bool {
    kept.iter().any(|place| {
        place
            .compare_exchange(0, class, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    })
}

/// The player changed a setting: one of ours is known by where its value is, and the game is not
/// told of it.
unsafe extern "C" fn changed(page: u64, address: u64) -> u64 {
    if let Some((tab, row)) = model::row_of_place(address) {
        let kept = model::value(tab, row);
        let form = model::rows(tab).map(|rows| rows.shapes[row].form);
        let value = match (form, references::scale()) {
            (Some(Form::Gauge), Some(scale)) => scale.step(kept),
            _ => u8::from(kept as u8 != 0),
        };
        note(Event::Set {
            tab,
            row,
            version: model::seen(tab),
            value,
        });
        return 0;
    }
    // SAFETY: as in `tabs`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64) -> u64 = std::mem::transmute(NEXT_VALUE.address());
        next(page, address)
    }
}

/// The widgets of a page attached to the screen: the pause menu's loses its Game row on a server,
/// and may say which label is the Store's.
unsafe extern "C" fn attach(node: u64, root: u64, first: u64) -> u64 {
    if let Some(image) = Image::get() {
        game_entry::attached(image, root);
    }
    if let Some(image) = game() {
        entries::attached(image, root);
    }
    // SAFETY: as in `tabs`.
    unsafe {
        let next: unsafe extern "C" fn(u64, u64, u64) -> u64 =
            std::mem::transmute(NEXT_ATTACH.address());
        next(node, root, first)
    }
}

/// A text looked up by its hash: ours are answered, every other is the game's.
unsafe extern "C" fn find(table: *mut u64, hash: u32, exact: u8, found: *mut u64) -> usize {
    if let Some(entry) = model::TEXTS.entry(hash) {
        // SAFETY: what the game handed its lookup.
        unsafe { answer_tables(table, found) };
        return entry;
    }
    if let Some(entry) = entries::answer(hash) {
        // SAFETY: as above.
        unsafe { answer_tables(table, found) };
        return entry;
    }
    // SAFETY: as in `tabs`.
    unsafe {
        let next: FindText = std::mem::transmute(NEXT_TEXT.address());
        next(table, hash, exact, found)
    }
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    #[test]
    fn events_come_out_as_they_were_noted() {
        let pressed = Event::Pressed {
            tab: 3,
            row: 64,
            version: 8,
        };
        let set = Event::Set {
            tab: 1,
            row: 2,
            version: 4,
            value: 10,
        };
        let others = [
            Event::NoButton { tab: 3 },
            Event::Input { class: 0x631_8160 },
        ];
        note(pressed);
        note(set);
        for event in others {
            note(event);
        }
        assert_eq!(events(), [pressed, set, others[0], others[1]]);
        assert!(events().is_empty());
    }

    #[test]
    fn a_page_with_no_tab_open_or_one_that_cannot_be_read_has_none_of_ours() {
        const PAGE: u64 = 0x10_0000;
        let mut memory = Made::default();
        assert_eq!(open_tab(&memory, PAGE), None);
        memory.put_u32(PAGE + PAGE_OPEN_TAB, u32::MAX);
        memory.put_u64(PAGE + PAGE_TAB_ARRAY, 0x20_0000);
        assert_eq!(open_tab(&memory, PAGE), None);
        memory.put_u32(PAGE + PAGE_OPEN_TAB, 1);
        memory.put_u64(0x20_0008, 0x30_0000);
        memory.put_u32(0x30_0000 + TAB_ID, 0x1B24_3ADF);
        assert_eq!(open_tab(&memory, PAGE), None, "a tab of the game's");
    }

    /// The owner's test of 2026-12-25: a page with one button that has no help line. The player was
    /// on it without ever moving to it.
    #[test]
    fn the_only_button_of_a_page_is_the_one_that_is_pressed() {
        const PAGE: u64 = 0x10_0000;
        const SECTION: u64 = 0x20_0000;
        const ROW_ARRAY: u64 = 0x30_0000;
        const ROW: u64 = 0x40_0000;
        /// The tab of this test's own, and another.
        const TAB: usize = 9;
        const ANOTHER: usize = 8;
        model::TEXTS.start(0x5000_0000, 0x1_4000_0000);
        let button = |greyed| model::Row {
            form: Form::Button,
            label: "Press me".into(),
            greyed,
            ..model::Row::default()
        };
        let show = |greyed| {
            let view = model::View {
                sections: vec![model::Section {
                    heading: "Test".into(),
                    rows: vec![button(greyed)],
                }],
                ..model::View::default()
            };
            let version = write(TAB, &view);
            model::filled(TAB, version);
            version
        };
        let mut memory = Made::default();
        let rows = PAGE + code::PAGE_MODEL;
        memory.put_u32(PAGE + code::PAGE_FOCUSED_ROW, 0);
        memory.put_u32(rows + code::MODEL_SECTIONS, 1);
        memory.put_u64(rows + code::MODEL_SECTION_ARRAY, SECTION);
        memory.put(SECTION + code::SECTION_SHOWN, &[1]);
        memory.put_u32(SECTION + code::SECTION_ROWS, 1);
        memory.put_u64(SECTION + code::SECTION_ROW_ARRAY, ROW_ARRAY);
        memory.put_u64(ROW_ARRAY, ROW);
        memory.put(ROW + code::ROW_STATE, &[0]);
        memory.put_u32(ROW + code::ROW_LABEL, model::words(TAB, 0).0);
        let version = show(false);
        assert_eq!(focused_row(&memory, PAGE, TAB), Some(0));
        let press = Event::Pressed {
            tab: TAB,
            row: 0,
            version,
        };
        assert_eq!(pressed(TAB, 0), Some(press));
        assert_eq!(focused_row(&memory, PAGE, ANOTHER), None);
        show(true);
        assert_eq!(pressed(TAB, 0), None, "a greyed one");
        memory.put_u32(ROW + code::ROW_LABEL, 0x2226_FB22);
        assert_eq!(focused_row(&memory, PAGE, TAB), None, "a row of the game's");
    }

    #[test]
    fn an_input_is_noted_once_and_only_while_there_is_room() {
        let kept = [const { AtomicU64::new(0) }; 2];
        for class in [5, 6] {
            assert!(!known_input(&kept, class));
            assert!(keep_input(&kept, class));
            assert!(known_input(&kept, class));
        }
        assert!(known_input(&kept, 7), "no place for it");
        assert!(!keep_input(&kept, 7));
    }
}

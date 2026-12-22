// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What our tabs show, ready for the hooks: the framework's tick writes a tab, the game's UI
//! thread reads it while it fills that tab. Everything is in fixed arrays of numbers that never
//! move; the words are in [`Texts`]. A tab is written between two changes of its version, and a
//! reader that sees the version change reads again, so it never fills a tab from two halves.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering, fence};

use super::texts::{MOST_WORDS, Texts};

/// The most tabs of ours: four entries of six pages.
pub const TABS: usize = 24;
/// The most sections and rows of a tab; a row more than a page has, for the one that leads back.
pub const SECTIONS: usize = 8;
pub const ROWS: usize = 65;

/// A tab's texts: its label and its help, a heading a section, a label and a help a row.
const LABEL: usize = 0;
const HELP: usize = 1;
const HEADINGS: usize = 2;
const ROW_TEXTS: usize = HEADINGS + SECTIONS;
const TAB_TEXTS: usize = ROW_TEXTS + ROWS * 2;

/// The words of the game's own Store entry, when a server gives it others: after the tabs'.
const STORE: usize = TABS * TAB_TEXTS;

/// Our texts, a run of [`TAB_TEXTS`] for each tab, then [`STORE`].
pub(super) static TEXTS: Texts<{ STORE + 1 }> = Texts::new();

/// How a row is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    /// A line that cannot be pressed.
    #[default]
    Line,
    Button,
    /// The game's own switch: 0 or 1.
    Switch,
    /// The game's own gauge: 0 to 10.
    Gauge,
}

impl Form {
    const ALL: [Self; 4] = [Self::Line, Self::Button, Self::Switch, Self::Gauge];
}

/// A row as a tab shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub form: Form,
    pub label: String,
    pub help: String,
    pub greyed: bool,
    pub value: u8,
}

/// A heading and its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub heading: String,
    pub rows: Vec<Row>,
}

/// A tab as it is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub label: String,
    pub help: String,
    pub sections: Vec<Section>,
}

/// A row as the hooks read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Shape {
    pub form: Form,
    pub section: usize,
    pub greyed: bool,
    pub help: bool,
}

/// Where [`Shape`]'s parts are in a row's number.
const SECTION_SHIFT: u32 = 8;
const GREYED: u32 = 1 << 16;
const HAS_HELP: u32 = 1 << 17;
const PART: u32 = 0xFF;

impl Shape {
    fn pack(self) -> u32 {
        let flag = |on: bool, bit: u32| if on { bit } else { 0 };
        self.form as u32
            | (self.section as u32) << SECTION_SHIFT
            | flag(self.greyed, GREYED)
            | flag(self.help, HAS_HELP)
    }

    fn unpack(number: u32) -> Self {
        Self {
            form: Form::ALL[(number & PART) as usize % Form::ALL.len()],
            section: (number >> SECTION_SHIFT & PART) as usize,
            greyed: number & GREYED != 0,
            help: number & HAS_HELP != 0,
        }
    }
}

/// A tab in numbers.
struct Tab {
    /// Even while the tab is whole, odd while it is written: half of it is the tab's version.
    version: AtomicU32,
    count: AtomicUsize,
    rows: [AtomicU32; ROWS],
    /// The value of each row. The game's switches and gauges read and write these places
    /// themselves, for as long as a row of the tab is on screen.
    values: [AtomicU64; ROWS],
    /// The version the game last filled the tab from.
    filled: AtomicU32,
}

static MODEL: [Tab; TABS] = [const {
    Tab {
        version: AtomicU32::new(0),
        count: AtomicUsize::new(0),
        rows: [const { AtomicU32::new(0) }; ROWS],
        values: [const { AtomicU64::new(0) }; ROWS],
        filled: AtomicU32::new(0),
    }
}; TABS];

/// The tabs the next opening of Settings gets, in order: how many, then which.
static ORDER_COUNT: AtomicUsize = AtomicUsize::new(0);
static ORDER: [AtomicUsize; TABS] = [const { AtomicUsize::new(0) }; TABS];

/// How often a reader looks again at a tab that changes as it reads.
const TRIES: usize = 1000;

/// The rows of a tab as they were at one version.
pub(super) struct Rows {
    pub version: u32,
    pub count: usize,
    pub shapes: [Shape; ROWS],
}

/// Which of our texts a hash is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Named {
    Tab(usize),
    /// A tab's row, by its label or its help.
    RowLabel(usize, usize),
    RowHelp(usize, usize),
    Other,
}

/// What the text `hash` is of ours.
pub(super) fn named(hash: u32) -> Option<Named> {
    let index = TEXTS.index(hash).filter(|&index| index < STORE)?;
    let (tab, text) = (index / TAB_TEXTS, index % TAB_TEXTS);
    Some(match text {
        LABEL => Named::Tab(tab),
        text if text < ROW_TEXTS => Named::Other,
        text if (text - ROW_TEXTS).is_multiple_of(2) => {
            Named::RowLabel(tab, (text - ROW_TEXTS) / 2)
        }
        text => Named::RowHelp(tab, (text - ROW_TEXTS) / 2),
    })
}

/// Write the Store entry's words.
pub(super) fn write_store(words: &str) {
    TEXTS.set(STORE, &crate::ui::words(words, MOST_WORDS));
}

/// The text with the Store entry's words.
pub(super) fn store_entry() -> Option<usize> {
    TEXTS.entry(TEXTS.hash(STORE))
}

/// A tab's id for the game: its label's hash, which nothing of the game has. 0 while our hashes
/// are not known.
pub(super) fn id(tab: usize) -> u32 {
    TEXTS.hash(tab * TAB_TEXTS + LABEL)
}

/// The tab with this id.
pub(super) fn tab(id: u32) -> Option<usize> {
    match named(id) {
        Some(Named::Tab(tab)) => Some(tab),
        _ => None,
    }
}

pub(super) fn help(tab: usize) -> u32 {
    TEXTS.hash(tab * TAB_TEXTS + HELP)
}

pub(super) fn heading(tab: usize, section: usize) -> u32 {
    TEXTS.hash(tab * TAB_TEXTS + HEADINGS + section)
}

/// A row's label and help.
pub(super) fn words(tab: usize, row: usize) -> (u32, u32) {
    let label = tab * TAB_TEXTS + ROW_TEXTS + row * 2;
    (TEXTS.hash(label), TEXTS.hash(label + 1))
}

/// The place of a row's value, for the game.
pub(super) fn value_place(tab: usize, row: usize) -> u64 {
    MODEL[tab].values[row].as_ptr() as u64
}

/// The row whose value is at `place`.
pub(super) fn row_of_place(place: u64) -> Option<(usize, usize)> {
    MODEL.iter().enumerate().find_map(|(tab, held)| {
        let from = place.checked_sub(held.values.as_ptr() as u64)? as usize;
        let row = from / size_of::<AtomicU64>();
        (from.is_multiple_of(size_of::<AtomicU64>()) && row < ROWS).then_some((tab, row))
    })
}

pub(super) fn value(tab: usize, row: usize) -> u64 {
    MODEL[tab].values[row].load(Ordering::Acquire)
}

/// The rows of `tab`, whole; `None` when it kept changing.
pub(super) fn rows(tab: usize) -> Option<Rows> {
    let held = &MODEL[tab];
    for _ in 0..TRIES {
        let version = held.version.load(Ordering::Acquire);
        if !version.is_multiple_of(2) {
            std::hint::spin_loop();
            continue;
        }
        let count = held.count.load(Ordering::Relaxed).min(ROWS);
        let shapes =
            std::array::from_fn(|row| Shape::unpack(held.rows[row].load(Ordering::Relaxed)));
        fence(Ordering::Acquire);
        if held.version.load(Ordering::Relaxed) == version {
            return Some(Rows {
                version,
                count,
                shapes,
            });
        }
    }
    None
}

/// The game filled `tab` from its version `version`.
pub(super) fn filled(tab: usize, version: u32) {
    MODEL[tab].filled.store(version, Ordering::Release);
}

/// The version the player sees of `tab`: the one the game last filled it from.
pub(super) fn seen(tab: usize) -> u32 {
    MODEL[tab].filled.load(Ordering::Acquire)
}

/// Whether `tab` changed since the game last filled it.
pub(super) fn changed(tab: usize) -> bool {
    MODEL[tab].version.load(Ordering::Acquire) != seen(tab)
}

/// The tabs of the next opening.
pub(super) fn order() -> impl Iterator<Item = usize> {
    let count = ORDER_COUNT.load(Ordering::Acquire).min(TABS);
    ORDER[..count]
        .iter()
        .map(|tab| tab.load(Ordering::Relaxed))
        .filter(|&tab| tab < TABS)
}

// --- What the tick writes ------------------------------------------------------------------------

/// The tabs the next opening of Settings shows after the game's, in order.
pub fn show(tabs: &[usize]) {
    // Fewer first, so a reader between the two never reads a place that was not written.
    ORDER_COUNT.store(0, Ordering::Release);
    for (place, tab) in ORDER.iter().zip(tabs) {
        place.store(*tab, Ordering::Relaxed);
    }
    ORDER_COUNT.store(tabs.len().min(TABS), Ordering::Release);
}

/// Write `view` to `tab`; `to_place` gives the bytes the game keeps a row's value in. The version
/// it has from now on, by which [`super::pages::Event`] names what the player saw. The tick's
/// alone.
pub(super) fn write(tab: usize, view: &View, to_place: impl Fn(Form, u8) -> u64) -> u32 {
    let held = &MODEL[tab];
    let set = |text: usize, words: &str| {
        TEXTS.set(tab * TAB_TEXTS + text, &crate::ui::words(words, MOST_WORDS));
    };
    let version = held.version.load(Ordering::Relaxed);
    held.version
        .store(version.wrapping_add(1), Ordering::Relaxed);
    fence(Ordering::Release);
    set(LABEL, &view.label);
    set(HELP, &view.help);
    let mut count = 0;
    for (number, section) in view.sections.iter().take(SECTIONS).enumerate() {
        set(HEADINGS + number, &section.heading);
        for row in &section.rows {
            if count == ROWS {
                break;
            }
            set(ROW_TEXTS + count * 2, &row.label);
            set(ROW_TEXTS + count * 2 + 1, &row.help);
            let shape = Shape {
                form: row.form,
                section: number,
                greyed: row.greyed,
                help: !row.help.is_empty(),
            };
            held.rows[count].store(shape.pack(), Ordering::Relaxed);
            held.values[count].store(to_place(row.form, row.value), Ordering::Relaxed);
            count += 1;
        }
    }
    held.count.store(count, Ordering::Relaxed);
    let whole = version.wrapping_add(2);
    held.version.store(whole, Ordering::Release);
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model is one for the process: each test has tabs of its own.
    const WRITTEN: usize = 0;
    const RACED: usize = 1;
    const PLACES: usize = 2;

    fn row(form: Form, label: &str) -> Row {
        Row {
            form,
            label: label.into(),
            value: 3,
            ..Row::default()
        }
    }

    fn view(sections: &[usize]) -> View {
        View {
            label: "Garage".into(),
            help: String::new(),
            sections: sections
                .iter()
                .map(|rows| Section {
                    heading: "My car".into(),
                    rows: vec![row(Form::Gauge, "Horn"); *rows],
                })
                .collect(),
        }
    }

    #[test]
    fn a_shape_is_read_back_as_it_was_written() {
        for form in Form::ALL {
            for greyed in [false, true] {
                let shape = Shape {
                    form,
                    section: SECTIONS - 1,
                    greyed,
                    help: !greyed,
                };
                assert_eq!(Shape::unpack(shape.pack()), shape);
            }
        }
    }

    #[test]
    fn a_tab_is_read_as_it_was_written_and_cut_at_its_most_rows() {
        let version = write(WRITTEN, &view(&[2, 3]), |_, value| u64::from(value) * 2);
        let rows = rows(WRITTEN).unwrap();
        assert_eq!((rows.version, rows.count), (version, 5));
        assert_eq!(rows.shapes[1].section, 0);
        assert_eq!(rows.shapes[2].section, 1);
        assert_eq!(value(WRITTEN, 4), 6);
        assert!(changed(WRITTEN));
        filled(WRITTEN, version);
        assert!(!changed(WRITTEN) && seen(WRITTEN) == version);
        write(WRITTEN, &view(&[60, 60]), |_, _| 0);
        assert_eq!(super::rows(WRITTEN).unwrap().count, ROWS);
        assert!(changed(WRITTEN));
    }

    #[test]
    fn a_reader_never_sees_half_of_a_tab() {
        write(RACED, &view(&[1]), |_, _| 0);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                for turn in 0..2000 {
                    // Either one row in one section, or eight rows in eight.
                    let shown = if turn % 2 == 0 {
                        view(&[1; SECTIONS])
                    } else {
                        view(&[1])
                    };
                    write(RACED, &shown, |_, _| 0);
                }
            });
            while !writer.is_finished() {
                let Some(rows) = rows(RACED) else { continue };
                let last = rows.shapes[rows.count - 1].section;
                assert_eq!(rows.count, last + 1);
                assert!(rows.count == 1 || rows.count == SECTIONS);
            }
        });
    }

    #[test]
    fn a_value_is_found_by_its_place() {
        for (tab, row) in [(PLACES, 0), (PLACES, ROWS - 1), (TABS - 1, 7)] {
            assert_eq!(row_of_place(value_place(tab, row)), Some((tab, row)));
        }
        assert_eq!(row_of_place(value_place(PLACES, 1) + 1), None);
        assert_eq!(row_of_place(0x1000), None);
    }

    #[test]
    fn the_order_is_the_last_one_shown() {
        show(&[3, 1, 2]);
        assert_eq!(order().collect::<Vec<_>>(), [3, 1, 2]);
        show(&[]);
        assert_eq!(order().count(), 0);
    }
}

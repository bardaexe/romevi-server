// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stock screens our tiles borrow, filled with the resources' words while one of ours is
//! open: the Settings screen (its head, its rows, its section's extra row, and the list page its
//! second row opens) and the Gallery's head (its albums are `gallery`'s).
//!
//! A screen's words are the text labels it reads when it opens: while ours is open they have the
//! resource's words (`text::set`), and the game's again when it closes.
//!
//! **The extra row.** The Settings screen has a plug-in section its script shows only in some
//! saves: a section title and a plug-in row ([`PLUGIN_ROW`]). Its data object holds bools for
//! them (section shown, row shown) [`ROWS_BACK`] bytes before the row's label (VISE's finding).
//! While a screen of ours with three rows is up they are set to 1 and notified; the script's own
//! values are kept (also when it writes them again) and put back after.
//!
//! **The list page.** Row 1 of the Settings screen opens its Ringtone page: a list of
//! [`super::MOST_LIST_ROWS`] rows (field [`SETTINGS_LIST`] of the Settings object; wrappers
//! holding items whose label at [`PAGE_ITEM_LABEL`] wins over their own words). An app with a
//! list lets that row through; once the page is built (its first row has the focus) its items get
//! our labels and the list is cut to our rows. When the page closes the script gets its labels
//! and length back; if the object moved meanwhile, that happens when the Settings screen is next
//! seen. Each row has two labels of our own, and a new list takes the other set: the UI draws an
//! item again only when its label changes.
//!
//! Ported from FasterMP's `mods/sixm/src/game_home.rs` (pull request #325, by RoxiiCz).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use super::home::{
    self, ARRAY_ELEMENTS, ARRAY_LENGTH, ELEMENT, LIST_CHANGES, LIST_COUNT, LIST_STORAGE,
    WRAPPER_ITEM, notify_held,
};
use super::{MOST_LIST_ROWS, MOST_ROWS, Screen, byte, class_of, code, events, put8, put32, text};
use super::{word, word32};

/// The Settings screen's labels: its head's two lines, its two rows, its section's title and the
/// section's (plug-in) row.
const HEAD_LABEL: u32 = 0x0C71_08C0;
const SUB_LABEL: u32 = 0x8C61_189D;
const ROW_LABELS: [u32; 2] = [0xBF03_BCA5, 0x2680_6143];
const SECTION_LABEL: u32 = 0x4E69_2A09;
pub const PLUGIN_ROW: u32 = 0x22D8_A919;
/// The Gallery's head.
const GALLERY_HEAD: u32 = 0x82EE_0DB3;
/// The Settings screen's rows as its script counts them: the section's title is 2 and cannot be
/// chosen, its row is 3.
const SECTION_INDEX: u32 = 2;
const PLUGIN_INDEX: u32 = 3;
/// Where the plug-in row's bools start before its label, and how many are set for its row.
const ROWS_BACK: usize = 8;
const PLUGIN_BOOLS: usize = 2;
/// The fields of a notify the plug-in row's label may sit at (after a short field).
const LABEL_SLACK: [usize; 3] = [0, 2, 4];

const SETTINGS_CLASS: u32 = 0x4503_D726;
const SETTINGS_HEAD: usize = 0x40;
const SETTINGS_LIST: usize = 0x90;
/// Where the plug-in row's label sits in the Settings object.
const SETTINGS_PLUGIN_LABEL: usize = 0x58;
const PAGE_LIST_CLASS: u32 = 0x847B_8FC4;
const PAGE_STORAGE_CLASS: u32 = 0xE4BF_15E8;
const PAGE_WRAPPER_CLASS: u32 = 0x3300_F2B0;
const PAGE_ITEM_CLASS: u32 = 0x4B8D_3A8D;
const PAGE_ITEM_LABEL: usize = 0x10;
/// The most rows a page list is believed to have.
const MOST_PAGE: u32 = 64;
/// The label banks: two labels a row.
const BANKS: usize = 2;

/// A borrowed screen of one of our apps.
#[derive(Clone, Debug, Default)]
struct Borrowed {
    id: u32,
    settings: bool,
    /// Its words while open: (label, words).
    texts: Vec<(u32, String)>,
    /// Whether its section's extra row shows.
    extra: bool,
    /// The rows of its list page, and two labels of our own a row.
    list: Vec<String>,
    list_labels: Vec<u32>,
    list_bank: usize,
}

static BORROWED: Mutex<Vec<Borrowed>> = Mutex::new(Vec::new());

fn with<R>(work: impl FnOnce(&mut Vec<Borrowed>) -> R) -> R {
    work(
        &mut BORROWED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
}

/// The words of a Settings screen, by label.
fn settings_texts(
    title: &str,
    subtitle: &str,
    rows: &[String],
    section: &str,
) -> Vec<(u32, String)> {
    let mut texts = Vec::new();
    for (label, words) in [(HEAD_LABEL, title), (SUB_LABEL, subtitle)] {
        if !words.is_empty() {
            texts.push((label, words.to_owned()));
        }
    }
    for (label, words) in ROW_LABELS.iter().zip(rows) {
        texts.push((*label, words.clone()));
    }
    if let Some(row) = rows.get(ROW_LABELS.len()) {
        // A section without a title of its own shows its row's words twice: a blank instead.
        let title = if section.is_empty() { " " } else { section };
        texts.push((SECTION_LABEL, title.to_owned()));
        texts.push((PLUGIN_ROW, row.clone()));
    }
    texts
}

/// Our app `id` borrows `screen`: its words from its next opening (the list page at once).
pub(super) fn set(id: u32, screen: &Screen) -> Result<(), String> {
    let (settings, texts, extra, list) = match screen {
        Screen::None => {
            with(|all| all.retain(|borrowed| borrowed.id != id));
            return Ok(());
        }
        Screen::Settings {
            title,
            subtitle,
            rows,
            section,
            list,
        } => {
            if rows.len() > MOST_ROWS || list.len() > MOST_LIST_ROWS {
                return Err("too many rows".into());
            }
            let texts = settings_texts(title, subtitle, rows, section);
            (true, texts, rows.len() > ROW_LABELS.len(), list.clone())
        }
        Screen::Gallery { head, .. } => {
            let texts = if head.is_empty() {
                Vec::new()
            } else {
                vec![(GALLERY_HEAD, head.clone())]
            };
            (false, texts, false, Vec::new())
        }
    };
    let had = with(|all| {
        all.iter()
            .find(|b| b.id == id)
            .map(|b| b.list_labels.len() / BANKS)
    });
    // Labels of our own, once a row and app (outside the lock).
    let mut more = Vec::new();
    for row in had.unwrap_or(0)..list.len() {
        for bank in 0..BANKS {
            more.push(text::label(&format!(
                "romevi phone {id:08x} row {row} {bank}"
            ))?);
        }
    }
    let open = events::open_app() == id;
    let (list_changed, extra_changed) = with(|all| {
        if !all.iter().any(|b| b.id == id) {
            all.push(Borrowed {
                id,
                ..Borrowed::default()
            });
        }
        let Some(borrowed) = all.iter_mut().find(|b| b.id == id) else {
            return (false, false);
        };
        borrowed.list_labels.extend(more);
        let list_changed = borrowed.list != list;
        if list_changed {
            borrowed.list_bank ^= 1;
        }
        let extra_changed = borrowed.extra != extra;
        borrowed.settings = settings;
        borrowed.texts = texts.clone();
        borrowed.extra = extra;
        borrowed.list = list;
        (list_changed, extra_changed)
    });
    if open {
        for (label, words) in &texts {
            let _ = text::set(*label, words);
        }
        if extra_changed {
            REARM.store(u32::from(extra) + 1, Ordering::Release);
        }
        if list_changed && events::list_filled() {
            PAGE_REFILL.store(true, Ordering::Release);
        }
    }
    Ok(())
}

/// Only the apps `ids` borrow screens now.
pub(super) fn keep(ids: &[u32]) {
    with(|all| all.retain(|borrowed| ids.contains(&borrowed.id)));
}

/// The row of `app`'s screen a record's index names, as the resource counts them: none for the
/// Settings section's title.
pub(super) fn row_of(app: u32, index: u32) -> Option<u32> {
    let settings = with(|all| all.iter().any(|b| b.id == app && b.settings));
    if !settings {
        return Some(index);
    }
    match index {
        SECTION_INDEX => None,
        PLUGIN_INDEX => Some(SECTION_INDEX),
        index => Some(index),
    }
}

/// Our app's screen opened (on) or closed: its words go on or off. From the peek, which holds the
/// UI lock.
pub(super) fn screen(app: u32, on: bool) {
    if app == 0 {
        return;
    }
    let Some((texts, extra)) = with(|all| {
        all.iter()
            .find(|b| b.id == app)
            .map(|b| (b.texts.clone(), b.extra))
    }) else {
        // Not ours, or its app went while the screen was open: the forced rows still go, or the
        // real Settings screen keeps them.
        if !on {
            rows_arm(0, notify_held);
        }
        return;
    };
    rows_arm(if on && extra { PLUGIN_BOOLS } else { 0 }, notify_held);
    for (label, words) in &texts {
        if on {
            let _ = text::set(*label, words);
        } else {
            text::clear(*label);
        }
    }
}

// ---- the extra row ---------------------------------------------------------------------------

/// A changed row count for the open screen (count + 1), set at the next field notify (the
/// script's thread).
static REARM: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct RowForce {
    /// How many bools to set (0: none).
    count: usize,
    /// Where the label sits (0: not found yet in this screen).
    at: usize,
    /// Where it sat when last found (kept across openings).
    last: usize,
    saved: [u8; PLUGIN_BOOLS],
}

static ROWS: Mutex<RowForce> = Mutex::new(RowForce {
    count: 0,
    at: 0,
    last: 0,
    saved: [0; PLUGIN_BOOLS],
});

fn rows() -> std::sync::MutexGuard<'static, RowForce> {
    ROWS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The bools before the label at `at`, if they all read as bools.
fn row_bools(at: usize, count: usize) -> Option<[u8; PLUGIN_BOOLS]> {
    let mut out = [0u8; PLUGIN_BOOLS];
    for (i, value) in out.iter_mut().enumerate().take(count) {
        *value = byte(at - ROWS_BACK + i).filter(|&v| v <= 1)?;
    }
    Some(out)
}

/// Where the plug-in row's label is, if a notify of `field` names it.
fn label_near(field: usize) -> Option<usize> {
    LABEL_SLACK
        .into_iter()
        .map(|slack| field + slack)
        .find(|&at| word32(at) == Some(PLUGIN_ROW))
}

/// The script notified `field`: the plug-in row's label found (its bools to 1), or one of the
/// bools written again (ours back over a 0).
pub(super) fn rows_notified(field: usize) {
    let mut put = Vec::new();
    {
        let mut force = rows();
        if force.count == 0 {
            // Kept for a later opening: the script writes the label only when it builds the
            // object.
            if let Some(at) = label_near(field) {
                force.last = at;
            }
            return;
        }
        let count = force.count;
        if let Some(at) = label_near(field) {
            let Some(now) = row_bools(at, count) else {
                return;
            };
            if force.at != at {
                force.saved = now;
                force.at = at;
            }
            put.extend(
                (0..count)
                    .filter(|&i| now[i] == 0)
                    .map(|i| at - ROWS_BACK + i),
            );
        } else if force.at != 0
            && (force.at - ROWS_BACK..force.at - ROWS_BACK + count).contains(&field)
        {
            let i = field - (force.at - ROWS_BACK);
            let Some(value) = byte(field).filter(|&v| v <= 1) else {
                return;
            };
            force.saved[i] = value;
            if value == 0 && word32(force.at) == Some(PLUGIN_ROW) {
                put.push(field);
            }
        }
    }
    for at in put {
        put8(at, 1);
        home::notify_field(at);
    }
}

/// Our screen opened (`count` bools to set) or closed (0): on close the script's values go back.
/// `notify` is how to notify (the peek holds the UI lock).
fn rows_arm(count: usize, notify: fn(usize)) {
    let mut force = rows();
    let (at, saved, had) = (force.at, force.saved, force.count);
    let last = if force.at != 0 { force.at } else { force.last };
    *force = RowForce {
        count,
        last,
        ..RowForce::default()
    };
    // The script writes the label only when it builds the object the first time: on a later
    // opening, the place found before is used again while the label still sits there.
    let mut put = Vec::new();
    if count > 0
        && last != 0
        && word32(last) == Some(PLUGIN_ROW)
        && let Some(now) = row_bools(last, count)
    {
        force.at = last;
        force.saved = now;
        put.extend(
            (0..count)
                .filter(|&i| now[i] == 0)
                .map(|i| last - ROWS_BACK + i),
        );
    }
    drop(force);
    if at != 0 && had != 0 && word32(at) == Some(PLUGIN_ROW) {
        for (i, value) in saved.iter().enumerate().take(had) {
            let at = at - ROWS_BACK + i;
            if byte(at).is_some_and(|now| now <= 1 && now != *value) {
                put8(at, *value);
                notify(at);
            }
        }
    }
    for at in put {
        put8(at, 1);
        notify(at);
    }
}

fn notify_quiet(field: usize) {
    let _ = home::notify_field(field);
}

// ---- the list page ---------------------------------------------------------------------------

/// The Settings object where its head was last notified.
static SETTINGS_AT: AtomicUsize = AtomicUsize::new(0);
/// Rows changed while the page is up: filled again at the next notify.
static PAGE_REFILL: AtomicBool = AtomicBool::new(false);

struct PageForce {
    /// The script's labels, by row.
    labels: Vec<u32>,
    /// Its length, and ours.
    count: u32,
    cut: u32,
    /// What fills the page now (0: none).
    app: u32,
    /// The script's values are still to be put back.
    dirty: bool,
}

static PAGE: Mutex<PageForce> = Mutex::new(PageForce {
    labels: Vec::new(),
    count: 0,
    cut: 0,
    app: 0,
    dirty: false,
});

fn page() -> std::sync::MutexGuard<'static, PageForce> {
    PAGE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct PageList {
    field: usize,
    list: usize,
    storage: usize,
    count: u32,
    changes: u32,
    length: u32,
}

/// The Settings object now: where its head was notified, or where its plug-in row's label was
/// (that one is notified each time the screen is built).
fn settings_object() -> Option<usize> {
    let force = rows();
    let (at, last) = (force.at, force.last);
    drop(force);
    let found = [
        SETTINGS_AT.load(Ordering::Acquire),
        at.wrapping_sub(SETTINGS_PLUGIN_LABEL),
        last.wrapping_sub(SETTINGS_PLUGIN_LABEL),
    ]
    .into_iter()
    .find(|&object| {
        class_of(object) == Some(SETTINGS_CLASS)
            && word32(object + SETTINGS_PLUGIN_LABEL) == Some(PLUGIN_ROW)
    });
    if let Some(object) = found {
        SETTINGS_AT.store(object, Ordering::Release);
    }
    found
}

fn page_list(object: usize) -> Option<PageList> {
    if object == 0 || class_of(object) != Some(SETTINGS_CLASS) {
        return None;
    }
    let field = object + SETTINGS_LIST;
    let list = word(field).filter(|&list| list != 0)?;
    if class_of(list) != Some(PAGE_LIST_CLASS) {
        return None;
    }
    let storage = word(list + LIST_STORAGE).filter(|&storage| storage != 0)?;
    if class_of(storage) != Some(PAGE_STORAGE_CLASS) {
        return None;
    }
    let page = PageList {
        field,
        list,
        storage,
        count: word32(list + LIST_COUNT)?,
        changes: word32(list + LIST_CHANGES)?,
        length: word32(storage + ARRAY_LENGTH)?,
    };
    (page.count <= page.length && page.length <= MOST_PAGE).then_some(page)
}

fn page_item(page: &PageList, i: u32) -> Option<usize> {
    let wrapper = word(page.storage + ARRAY_ELEMENTS + i as usize * ELEMENT).filter(|&w| w != 0)?;
    if class_of(wrapper) != Some(PAGE_WRAPPER_CLASS) {
        return None;
    }
    let item = word(wrapper + WRAPPER_ITEM).filter(|&item| item != 0)?;
    (class_of(item) == Some(PAGE_ITEM_CLASS)).then_some(item)
}

/// The title's notifies, with the UI lock held (`held`) or taken here.
fn page_notify(held: bool, field: usize) {
    if held {
        notify_held(field)
    } else {
        notify_quiet(field)
    }
}

fn page_appended(held: bool, field: usize) {
    if held {
        if let Some(base) = super::base() {
            // SAFETY: the title's appended notify (checked): `(field)`.
            let notify: extern "system" fn(usize) =
                unsafe { std::mem::transmute(base + code::NOTIFY_APPENDED.code.rva as usize) };
            notify(field);
        }
    } else {
        let _ = home::notify_appended(field);
    }
}

fn page_removed(held: bool, field: usize, index: u32) {
    if held {
        if let Some(base) = super::base() {
            // SAFETY: the title's removed notify (checked): `(field, index)`.
            let notify: extern "system" fn(usize, u32) =
                unsafe { std::mem::transmute(base + code::NOTIFY_REMOVED.rva as usize) };
            notify(field, index);
        }
    } else {
        let _ = home::notify_removed(field, index);
    }
}

/// Our labels into the page's items, the list cut to our rows.
fn page_fill(force: &mut PageForce, app: u32, labels: &[u32], held: bool) -> Result<u32, String> {
    let object = settings_object().ok_or("no Settings object")?;
    let page = page_list(object).ok_or("the Settings list is not as expected")?;
    let items: Vec<usize> = (0..page.count)
        .map(|i| page_item(&page, i))
        .collect::<Option<_>>()
        .ok_or("a row is not an item")?;
    let ours = labels.len().min(items.len()) as u32;
    *force = PageForce {
        labels: items
            .iter()
            .map(|&item| word32(item + PAGE_ITEM_LABEL).unwrap_or(0))
            .collect(),
        count: page.count,
        cut: ours,
        app,
        dirty: true,
    };
    for (item, &label) in items.iter().zip(labels) {
        put32(item + PAGE_ITEM_LABEL, label);
        page_notify(held, item + PAGE_ITEM_LABEL);
    }
    if ours < page.count {
        // The rows after ours stay in the array (alive), out of the count.
        put32(page.list + LIST_COUNT, ours);
        put32(page.list + LIST_CHANGES, page.changes.wrapping_add(1));
        for i in (ours..page.count).rev() {
            page_removed(held, page.field, i);
        }
    }
    Ok(ours)
}

/// The script's labels and length back: whether done.
fn page_restore(force: &mut PageForce, held: bool) -> bool {
    if !force.dirty {
        return true;
    }
    let Some(object) = settings_object() else {
        return false;
    };
    let Some(page) = page_list(object) else {
        return false;
    };
    if page.count == force.cut
        && force.count > force.cut
        && force.count <= page.length
        && (force.cut..force.count).all(|i| page_item(&page, i).is_some())
    {
        let mut changes = page.changes;
        for i in force.cut..force.count {
            changes = changes.wrapping_add(1);
            put32(page.list + LIST_COUNT, i + 1);
            put32(page.list + LIST_CHANGES, changes);
            page_appended(held, page.field);
        }
    }
    if let Some(page) = page_list(object) {
        for (i, &label) in force.labels.iter().enumerate() {
            if let Some(item) = page_item(&page, i as u32)
                && word32(item + PAGE_ITEM_LABEL) != Some(label)
            {
                put32(item + PAGE_ITEM_LABEL, label);
                page_notify(held, item + PAGE_ITEM_LABEL);
            }
        }
    }
    force.dirty = false;
    force.app = 0;
    true
}

/// The field hook: where the Settings object is now; a page left changed is put back once no
/// page of ours is up; changes asked for while ours is up.
pub(super) fn settings_notified(field: usize) {
    if let rearm @ 1.. = REARM.swap(0, Ordering::AcqRel) {
        let extra = rearm > 1;
        rows_arm(if extra { PLUGIN_BOOLS } else { 0 }, notify_quiet);
    }
    if word32(field) == Some(HEAD_LABEL)
        && word32(field + 4) == Some(SUB_LABEL)
        && let Some(object) = field.checked_sub(SETTINGS_HEAD)
        && class_of(object) == Some(SETTINGS_CLASS)
    {
        SETTINGS_AT.store(object, Ordering::Release);
        let mut force = page();
        if force.dirty && !events::list_filled() {
            page_restore(&mut force, false);
        }
    }
    if PAGE_REFILL.swap(false, Ordering::AcqRel) && events::list_filled() {
        let app = page().app;
        let Some((rows, labels)) = page_rows(app) else {
            return;
        };
        words_for(&rows, &labels);
        let mut force = page();
        if page_restore(&mut force, false)
            && let Err(error) = page_fill(&mut force, app, &labels, false)
        {
            tracing::warn!("phone: the list page was not filled again: {error}");
        }
    }
}

fn page_rows(app: u32) -> Option<(Vec<String>, Vec<u32>)> {
    with(|all| {
        all.iter()
            .find(|b| b.id == app && !b.list.is_empty())
            .map(|b| {
                let labels = (0..b.list.len())
                    .map(|i| b.list_labels[BANKS * i + b.list_bank])
                    .collect();
                (b.list.clone(), labels)
            })
    })
}

fn words_for(rows: &[String], labels: &[u32]) {
    for (label, words) in labels.iter().zip(rows) {
        let _ = text::set(*label, words);
    }
}

/// Whether row 1 of `app`'s borrowed screen opens a list of its own.
pub(super) fn has_list(app: u32) -> bool {
    with(|all| all.iter().any(|b| b.id == app && !b.list.is_empty()))
}

/// The list page of `app` was built (`on`) or left: from the peek, which holds the UI lock.
pub(super) fn list_page(app: u32, on: bool) {
    let mut force = page();
    if !on {
        if force.dirty && !page_restore(&mut force, true) {
            tracing::info!("phone: the list page goes back when the Settings screen is next seen");
        }
        return;
    }
    let Some((rows, labels)) = page_rows(app) else {
        return;
    };
    words_for(&rows, &labels);
    if force.dirty && !page_restore(&mut force, true) {
        return;
    }
    if let Err(error) = page_fill(&mut force, app, &labels, true) {
        force.dirty = false;
        tracing::warn!("phone: the list page was not filled: {error}");
    }
}

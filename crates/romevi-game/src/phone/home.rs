// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The phone's home screen as the title's scripts build it, and the resources' tiles in it.
//!
//! The phone's script hands its data to the UI through five natives: an object registered by
//! name and one let go, a field it changed, a list it cleared and a text it made. The home screen
//! is the object named [`HOME_NAME`] of class [`HOME_CLASS`]; its grid (home + [`FIELD_GRID`]) is
//! cleared before the script fills it, and the "N Notifications" text (one of [`CARD_COUNTS`])
//! closes the fill. Only there, on the script's thread and right after the title's own code, are
//! tiles taken out and added ([`fill`]): a new tile is a wrapper and an item made by the VM's own
//! `new`, stored by its array store (which keeps the collector's barrier), told to the UI field
//! by field and as appended; a hidden one is moved out and told as removed.
//!
//! A tile that borrows a stock screen carries the stock app's id (so the game opens that screen);
//! its focus is read as ours by its place in the grid ([`translate`]). While one of ours has the
//! focus, the home screen's name fields show its name ([`phone_event`]).
//!
//! Ported from FasterMP's `mods/sixm/src/game_home.rs` (pull request #325, by RoxiiCz).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use super::code::{self, Detour};
use super::{
    App, GALLERY, MOST_APPS, MOST_STOCK, SETTINGS, Screen, Setup, byte, class_of, copy, gallery,
    picture, put8, put32, put64, screens, story, text, ui_locked, word, word32,
};
use crate::callhook;
use crate::image::Image;

const HOME_NAME: u32 = 0x5AF9_E133;
pub(super) const HOME_CLASS: u32 = 0x910D_6A0F;
const WRAPPER_CLASS: u32 = 0x3300_F2B0;
const ITEM_CLASS: u32 = 0x5E56_4F80;
const CARD_COUNTS: [u32; 3] = [0xCC80_8DDD, 0xB779_D600, 0xA785_3678];

/// The grid's field, from the home's fields (object + [`OBJECT_FIELDS`]).
pub(super) const FIELD_GRID: usize = 0x28;
/// Where a VM object's fields start after its class.
pub(super) const OBJECT_FIELDS: usize = 0x8;
/// A list and its array, from the object start.
pub(super) const LIST_STORAGE: usize = 0x8;
pub(super) const LIST_COUNT: usize = 0x10;
pub(super) const LIST_CHANGES: usize = 0x14;
pub(super) const ARRAY_LENGTH: usize = 0x8;
const ARRAY_ROOM: usize = 0xC;
pub(super) const ARRAY_ELEMENTS: usize = 0x28;
pub(super) const WRAPPER_ITEM: usize = 0x8;
const WRAPPER_WORD: usize = 0x10;
/// The size of an array element.
pub(super) const ELEMENT: usize = 8;
/// A grid item's fields (from item + [`OBJECT_FIELDS`]).
const ITEM_ID: usize = 0x0;
const ITEM_LABEL: usize = 0x4;
const ITEM_ICON: usize = 0x8;
const ITEM_DOT: usize = 0x10;
const ITEM_ENABLED: usize = 0x11;
const ITEM_PULSE: usize = 0x12;
const ITEM_FIELDS: usize = 0x20;
/// The most tiles a grid is believed to have.
const MOST_TILES: u32 = 64;
/// A class's flags (class + this), and the ones a plain wrapper class has none of.
const CLASS_FLAGS: usize = 0x6C;
const NOT_PLAIN: u32 = 0x405C;
/// The home's fields the script fills for its own apps only: whether input goes to the home,
/// the focused app's label, its spoken label, whether its name shows.
const FIELD_INPUTS: usize = 0x40;
const FIELD_FOCUS_LABEL: usize = 0x44;
const FIELD_SPOKEN_LABEL: usize = 0x48;
const FIELD_SHOW_NAME: usize = 0x90;
/// The most fields of the home a field notify is looked at for.
const HOME_FIELDS: usize = 0x200;
/// Salt for an app's id, and the step to the next id when one is taken.
const ID_STEP: u32 = 0x9E37_79B9;

/// A tile of the home grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub id: u32,
    pub label: u32,
    pub icon: u64,
    pub dot: bool,
}

/// An app of a resource's in the grid.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ours {
    /// Its id in the game; its key, the server's.
    id: u32,
    key: u32,
    label: u32,
    icon_of: u32,
    picture: u64,
    dot: bool,
    /// The stock app whose screen it opens (0: none; its launch is taken).
    borrow: u32,
}

#[derive(Default)]
struct State {
    apps: Vec<Ours>,
    hidden: Vec<u32>,
    taken: Vec<u32>,
    badges: Vec<u32>,
    disabled: Vec<u32>,
    /// Stock tiles of the last fill, before any was hidden.
    stock: Vec<Tile>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// The detoured natives, in [`ON`]'s order, and where each goes on.
const REGISTER: usize = 0;
const UNREGISTER: usize = 1;
const FIELD: usize = 2;
const CLEARED: usize = 3;
const TEXT: usize = 4;
const HOOKS: [Detour; 5] = [
    code::REGISTER,
    code::UNREGISTER,
    code::FIELD,
    code::CLEARED,
    code::TEXT,
];
static TRAMPOLINES: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
static HOOKED: AtomicBool = AtomicBool::new(false);
/// The home's fields (object + 8), 0 when none is registered.
static HOME: AtomicUsize = AtomicUsize::new(0);
static FILLING: AtomicBool = AtomicBool::new(false);

/// The home's fields, if a home is registered.
fn home() -> Option<usize> {
    Some(HOME.load(Ordering::Acquire)).filter(|&home| home != 0)
}

/// The first `N` arguments of a native call (`*cell` is their array).
fn args<const N: usize>(cell: usize) -> Option<[u64; N]> {
    let array = word(cell).filter(|&array| array != 0)?;
    let mut out = [0u64; N];
    for (i, arg) in out.iter_mut().enumerate() {
        *arg = word(array + i * ELEMENT)? as u64;
    }
    Some(out)
}

/// The grid's list and array as they are now.
#[derive(Clone, Copy, Debug)]
struct Grid {
    list: usize,
    storage: usize,
    count: u32,
    changes: u32,
    room: u32,
    length: u32,
}

fn grid_of(home: usize) -> Result<Grid, &'static str> {
    let list = word(home + FIELD_GRID)
        .filter(|&list| list != 0)
        .ok_or("no grid list")?;
    let storage = word(list + LIST_STORAGE)
        .filter(|&storage| storage != 0)
        .ok_or("no grid storage")?;
    let grid = Grid {
        list,
        storage,
        count: word32(list + LIST_COUNT).ok_or("grid unreadable")?,
        changes: word32(list + LIST_CHANGES).ok_or("grid unreadable")?,
        room: word32(storage + ARRAY_ROOM).ok_or("grid unreadable")?,
        length: word32(storage + ARRAY_LENGTH).ok_or("grid unreadable")?,
    };
    if grid.count > grid.room
        || grid.room > MOST_TILES
        || grid.length < grid.count
        || grid.length > MOST_TILES
    {
        return Err("grid out of bounds");
    }
    Ok(grid)
}

fn element(grid: &Grid, i: u32) -> Option<usize> {
    word(grid.storage + ARRAY_ELEMENTS + i as usize * ELEMENT)
}

/// The wrapper at `i` and its item, if both are what a tile is.
fn tile_at(grid: &Grid, i: u32) -> Option<(usize, usize)> {
    let wrapper = element(grid, i).filter(|&wrapper| wrapper != 0)?;
    if class_of(wrapper) != Some(WRAPPER_CLASS) {
        return None;
    }
    let item = word(wrapper + WRAPPER_ITEM).filter(|&item| item != 0)?;
    (class_of(item) == Some(ITEM_CLASS)).then_some((wrapper, item))
}

fn read_tile(item: usize) -> Option<Tile> {
    let fields = item + OBJECT_FIELDS;
    Some(Tile {
        id: word32(fields + ITEM_ID)?,
        label: word32(fields + ITEM_LABEL)?,
        icon: word(fields + ITEM_ICON)? as u64,
        dot: byte(fields + ITEM_DOT)? != 0,
    })
}

/// The tiles of the grid of `home`.
fn read_grid(home: usize) -> Result<Vec<Tile>, &'static str> {
    let grid = grid_of(home)?;
    (0..grid.count)
        .map(|i| {
            tile_at(&grid, i)
                .and_then(|(_, item)| read_tile(item))
                .ok_or("not a tile")
        })
        .collect()
}

// ---- the VM's own functions ------------------------------------------------------------------

fn vm_new(base: usize, class: usize) -> Option<usize> {
    // SAFETY: the title's `new` (checked), on the script's thread inside one of its natives.
    let new: extern "system" fn(*mut usize, usize) =
        unsafe { std::mem::transmute(base + code::NEW.rva as usize) };
    let mut out = 0usize;
    new(&mut out, class);
    (out != 0).then_some(out)
}

fn vm_store(base: usize, array: usize, index: u32, value: usize) {
    // SAFETY: the title's array store (checked): `(array, index, value)`.
    let store: extern "system" fn(usize, u32, usize) =
        unsafe { std::mem::transmute(base + code::STORE.rva as usize) };
    store(array, index, value);
}

/// The title's field notify, with the UI lock taken here (re-entrant).
pub(super) fn notify_field(field: usize) -> bool {
    ui_locked(|base| {
        // SAFETY: the title's field notify (checked): `(field)`.
        let notify: extern "system" fn(usize) =
            unsafe { std::mem::transmute(base + code::NOTIFY_FIELD.rva as usize) };
        notify(field);
    })
    .is_some()
}

pub(super) fn notify_appended(field: usize) -> bool {
    ui_locked(|base| {
        // SAFETY: the title's appended notify (checked; the Gallery's detour lets ours through).
        let notify: extern "system" fn(usize) =
            unsafe { std::mem::transmute(base + code::NOTIFY_APPENDED.code.rva as usize) };
        notify(field);
    })
    .is_some()
}

pub(super) fn notify_removed(field: usize, index: u32) -> bool {
    ui_locked(|base| {
        // SAFETY: the title's removed notify (checked): `(field, index)`.
        let notify: extern "system" fn(usize, u32) =
            unsafe { std::mem::transmute(base + code::NOTIFY_REMOVED.rva as usize) };
        notify(field, index);
    })
    .is_some()
}

// ---- changing the grid (inside the fill, on the script's thread) -----------------------------

/// Takes the tile at `i` out of the grid: the ones after it move up.
fn remove_at(base: usize, home: usize, i: u32) -> Result<(), &'static str> {
    let grid = grid_of(home)?;
    if i >= grid.count {
        return Err("no such tile");
    }
    for j in i..grid.count - 1 {
        let next = element(&grid, j + 1).ok_or("tile unreadable")?;
        vm_store(base, grid.storage, j, next);
    }
    vm_store(base, grid.storage, grid.count - 1, 0);
    put32(grid.list + LIST_COUNT, grid.count - 1);
    put32(grid.list + LIST_CHANGES, grid.changes.wrapping_add(1));
    if !notify_removed(home + FIELD_GRID, i) {
        return Err("removed notify faulted");
    }
    Ok(())
}

/// The tile a new one copies: the last with an icon (of a plain wrapper class, so `new` makes the
/// wrapper young as the item will be). Its wrapper class, item class, item and wrapper word.
fn template(grid: &Grid) -> Option<(usize, usize, usize, usize)> {
    let mut found = None;
    for i in (0..grid.count).rev() {
        let Some((wrapper, item)) = tile_at(grid, i) else {
            continue;
        };
        let Some(wrapper_class) = word(wrapper) else {
            continue;
        };
        if word32(wrapper_class + CLASS_FLAGS).is_none_or(|flags| flags & NOT_PLAIN != 0) {
            continue;
        }
        let (Some(item_class), Some(wrapper_word)) = (word(item), word(wrapper + WRAPPER_WORD))
        else {
            continue;
        };
        let with_icon = word(item + OBJECT_FIELDS + ITEM_ICON).is_some_and(|key| key != 0);
        if found.is_none() || with_icon {
            found = Some((wrapper_class, item_class, item, wrapper_word));
        }
        if with_icon {
            break;
        }
    }
    found
}

/// The fields of a new tile's item.
struct NewTile {
    id: u32,
    label: u32,
    icon: u64,
    dot: bool,
}

/// Appends one tile.
fn append(base: usize, home: usize, tile: &NewTile) -> Result<(), &'static str> {
    let grid = grid_of(home)?;
    if grid.count >= grid.room {
        return Err("grid full");
    }
    let (wrapper_class, item_class, _, _) = template(&grid).ok_or("no tile to copy")?;
    let slot = grid.count;
    // The wrapper first, parked past the count: the array keeps it alive and the collector sees
    // it when the item is made.
    let wrapper = vm_new(base, wrapper_class).ok_or("wrapper not made")?;
    let grid = grid_of(home)?;
    if grid.count != slot || slot >= grid.room {
        return Err("grid changed");
    }
    vm_store(base, grid.storage, slot, wrapper);
    put32(grid.storage + ARRAY_LENGTH, grid.length.max(slot + 1));
    let item = vm_new(base, item_class).ok_or("item not made")?;
    // `new` may have moved what the arrays hold: read again.
    let grid = grid_of(home)?;
    if grid.count != slot {
        return Err("grid changed");
    }
    let live = element(&grid, slot)
        .filter(|&wrapper| wrapper != 0)
        .ok_or("wrapper lost")?;
    let (_, _, model_item, model_word) = template(&grid).ok_or("model lost")?;
    let mut fields = [0u8; ITEM_FIELDS];
    if !copy(model_item + OBJECT_FIELDS, &mut fields) {
        return Err("model unreadable");
    }
    let at = item + OBJECT_FIELDS;
    // SAFETY: the item was just made, with ITEM_FIELDS bytes after its class.
    unsafe { std::ptr::copy_nonoverlapping(fields.as_ptr(), at as *mut u8, ITEM_FIELDS) };
    put32(at + ITEM_ID, tile.id);
    put32(at + ITEM_LABEL, tile.label);
    put64(at + ITEM_ICON, tile.icon as usize);
    put8(at + ITEM_DOT, u8::from(tile.dot));
    put8(at + ITEM_ENABLED, 1);
    put8(at + ITEM_PULSE, 0);
    put64(live + WRAPPER_ITEM, item);
    put64(live + WRAPPER_WORD, model_word);
    for field in [ITEM_ID, ITEM_ICON, ITEM_DOT, ITEM_LABEL] {
        if !notify_field(at + field) {
            return Err("field notify faulted");
        }
    }
    let grid = grid_of(home)?;
    if grid.count != slot {
        return Err("grid changed");
    }
    let landed = tile_at(&grid, slot).and_then(|(_, item)| read_tile(item));
    if landed.is_none_or(|landed| landed.id != tile.id || landed.label != tile.label) {
        return Err("item not as written");
    }
    put32(grid.storage + ARRAY_LENGTH, grid.length.max(slot + 1));
    put32(grid.list + LIST_COUNT, slot + 1);
    put32(grid.list + LIST_CHANGES, grid.changes.wrapping_add(1));
    if !notify_appended(home + FIELD_GRID) {
        return Err("append notify faulted");
    }
    Ok(())
}

/// The stock tiles the server marks: a dot on those of `badges`, greyed out those of
/// `disabled`. Needs checking in game: that the grid shows the change and a greyed tile does not
/// launch (a launch of one is taken all the same).
fn mark_stock(home: usize, badges: &[u32], disabled: &[u32]) {
    if badges.is_empty() && disabled.is_empty() {
        return;
    }
    let Ok(grid) = grid_of(home) else { return };
    for i in 0..grid.count {
        let Some((_, item)) = tile_at(&grid, i) else {
            continue;
        };
        let fields = item + OBJECT_FIELDS;
        let Some(id) = word32(fields + ITEM_ID) else {
            continue;
        };
        if badges.contains(&id) {
            put8(fields + ITEM_DOT, 1);
            notify_field(fields + ITEM_DOT);
        }
        if disabled.contains(&id) {
            put8(fields + ITEM_ENABLED, 0);
            notify_field(fields + ITEM_ENABLED);
        }
    }
}

/// The icon a tile of ours shows: its picture once in the store, else its stock app's, else the
/// grid's last.
fn icon_for(app: &Ours, stock: &[Tile]) -> u64 {
    if app.picture != 0 && picture::ready(app.picture) {
        return app.picture;
    }
    let of = stock
        .iter()
        .find(|tile| tile.id == app.icon_of)
        .map_or(0, |tile| tile.icon);
    if of != 0 {
        return of;
    }
    stock
        .iter()
        .rev()
        .find(|tile| tile.icon != 0)
        .map_or(0, |tile| tile.icon)
}

/// At the fill's end: hidden stock tiles out, the resources' apps in.
fn fill(home: usize) {
    let Some(base) = super::base() else { return };
    let Ok(stock) = read_grid(home) else {
        tracing::warn!("phone: the home screen's grid was not read");
        return;
    };
    let (apps, hidden, badges, disabled) = with(|state| {
        state.stock = stock.clone();
        (
            state.apps.clone(),
            state.hidden.clone(),
            state.badges.clone(),
            state.disabled.clone(),
        )
    });
    for id in &hidden {
        let at = read_grid(home)
            .ok()
            .and_then(|tiles| tiles.iter().position(|tile| tile.id == *id));
        if let Some(i) = at
            && let Err(error) = remove_at(base, home, i as u32)
        {
            tracing::warn!("phone: stock tile {id:08X} not hidden: {error}");
            break;
        }
    }
    mark_stock(home, &badges, &disabled);
    for app in &apps {
        let tile = NewTile {
            id: if app.borrow != 0 { app.borrow } else { app.id },
            label: app.label,
            icon: icon_for(app, &stock),
            dot: app.dot,
        };
        if let Err(error) = append(base, home, &tile) {
            tracing::warn!("phone: tile of app {} not added: {error}", app.key);
            break;
        }
    }
    mark_borrowed(&read_grid(home).unwrap_or_default(), &apps);
}

/// The home whose grid is the list `field`, when the game registered it before the detours were in (a
/// join from single player): known by its class, as [`REGISTER`] knows it.
fn adopt(field: usize) -> Option<usize> {
    let home = field.checked_sub(FIELD_GRID)?;
    let object = home.checked_sub(OBJECT_FIELDS)?;
    (class_of(object) == Some(HOME_CLASS)).then(|| {
        HOME.store(home, Ordering::Release);
        home
    })
}

fn after(which: usize, cell: usize) {
    match which {
        REGISTER => {
            let Some([name, object]) = args::<2>(cell) else {
                return;
            };
            let (name, object) = (name as u32, object as usize);
            story::registered(object);
            if object != 0 && name == HOME_NAME && class_of(object) == Some(HOME_CLASS) {
                HOME.store(object + OBJECT_FIELDS, Ordering::Release);
            }
        }
        UNREGISTER => {
            let Some([object]) = args::<1>(cell) else {
                return;
            };
            let object = object as usize;
            if object != 0 && object + OBJECT_FIELDS == HOME.load(Ordering::Acquire) {
                *focus_slot() = None;
                HOME.store(0, Ordering::Release);
                FILLING.store(false, Ordering::Release);
            }
        }
        FIELD => {
            let Some([field]) = args::<1>(cell) else {
                return;
            };
            let field = field as usize;
            screens::rows_notified(field);
            screens::settings_notified(field);
            story::field_notified(field);
            if let Some(home) = home()
                && let Some(offset) = field.checked_sub(home).filter(|&o| o < HOME_FIELDS)
            {
                keep_focus(home, offset);
            }
        }
        CLEARED => {
            let Some([field]) = args::<1>(cell) else {
                return;
            };
            let Some(home) = home().or_else(|| adopt(field as usize)) else {
                return;
            };
            if field as usize == home + FIELD_GRID {
                FILLING.store(true, Ordering::Release);
            }
        }
        TEXT => {
            if !FILLING.load(Ordering::Acquire) {
                return;
            }
            let Some(texts) = args::<3>(cell) else {
                return;
            };
            if !texts.iter().any(|&v| CARD_COUNTS.contains(&(v as u32))) {
                return;
            }
            FILLING.store(false, Ordering::Release);
            if let Some(home) = home() {
                fill(home);
            }
        }
        _ => {}
    }
}

fn run(which: usize, cell: usize, context: usize) {
    // SAFETY: set before the entry was patched; the trampoline does what the title's entry did.
    let go: extern "system" fn(usize, usize) =
        unsafe { std::mem::transmute(TRAMPOLINES[which].load(Ordering::Acquire)) };
    go(cell, context);
    if HOOKED.load(Ordering::Acquire) {
        let _ = std::panic::catch_unwind(|| after(which, cell));
    }
}

extern "system" fn on_register(cell: usize, context: usize) {
    run(REGISTER, cell, context)
}
extern "system" fn on_unregister(cell: usize, context: usize) {
    run(UNREGISTER, cell, context)
}
extern "system" fn on_field(cell: usize, context: usize) {
    run(FIELD, cell, context)
}
extern "system" fn on_cleared(cell: usize, context: usize) {
    run(CLEARED, cell, context)
}
extern "system" fn on_text(cell: usize, context: usize) {
    run(TEXT, cell, context)
}

/// Put the detours in. At attach only, once the functions were checked.
pub(super) fn install(image: &Image) -> Result<(), String> {
    let ours: [usize; 5] = [
        on_register as *const () as usize,
        on_unregister as *const () as usize,
        on_field as *const () as usize,
        on_cleared as *const () as usize,
        on_text as *const () as usize,
    ];
    HOOKED.store(true, Ordering::Release);
    for ((hook, replacement), trampoline) in HOOKS.iter().zip(ours).zip(&TRAMPOLINES) {
        detour(image, hook, replacement, trampoline)?;
    }
    Ok(())
}

/// One entry detoured to `replacement`, `trampoline` set to what goes on.
pub(super) fn detour(
    image: &Image,
    hook: &Detour,
    replacement: usize,
    trampoline: &AtomicUsize,
) -> Result<(), String> {
    let moved = hook.moved_bytes();
    // SAFETY: at attach, before any game thread runs; the replacement has the entry's ABI.
    unsafe {
        callhook::chain_detour(
            image.at(hook.code.rva) as usize,
            &moved,
            replacement,
            trampoline,
        )
    }
    .map(|_| ())
    .map_err(|error| format!("{}: {error}", hook.code.name))
}

// ---- the name of a focused app of ours -------------------------------------------------------

#[derive(Clone, Copy)]
struct Focus {
    id: u32,
    label: u32,
    before: [u32; 2],
    shown_before: u8,
}

static FOCUS: Mutex<Option<Focus>> = Mutex::new(None);

fn focus_slot() -> std::sync::MutexGuard<'static, Option<Focus>> {
    FOCUS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The title's field notify, called where the UI lock is held already.
pub(super) fn notify_held(field: usize) {
    if let Some(base) = super::base() {
        // SAFETY: the title's field notify (checked): `(field)`.
        let notify: extern "system" fn(usize) =
            unsafe { std::mem::transmute(base + code::NOTIFY_FIELD.rva as usize) };
        notify(field);
    }
}

fn restore_focus(home: usize, notify: fn(usize)) {
    let Some(focus) = focus_slot().take() else {
        return;
    };
    for (i, offset) in [FIELD_FOCUS_LABEL, FIELD_SPOKEN_LABEL]
        .into_iter()
        .enumerate()
    {
        if word32(home + offset) == Some(focus.label) {
            put32(home + offset, focus.before[i]);
            notify(home + offset);
        }
    }
    if byte(home + FIELD_SHOW_NAME) == Some(1) && focus.shown_before != 1 {
        put8(home + FIELD_SHOW_NAME, focus.shown_before);
        notify(home + FIELD_SHOW_NAME);
    }
}

/// A record of the phone's event channel, from the peek (on the script's thread, with the UI lock
/// held), before the script reads it: our app's name while it has the focus.
pub(super) fn phone_event(raw: [u32; 3]) {
    use super::events::{ACTION, EXIT, FOCUS as FOCUSED, FOCUS_LOST};
    let Some(home) = home() else { return };
    let [kind, _, hash] = raw;
    if byte(home + FIELD_INPUTS) != Some(1) || (kind == ACTION && hash == EXIT) {
        restore_focus(home, notify_held);
        return;
    }
    if kind == FOCUS_LOST {
        if focus_slot().is_some_and(|focus| focus.id == hash) {
            restore_focus(home, notify_held);
        }
        return;
    }
    if kind != FOCUSED {
        return;
    }
    restore_focus(home, notify_held);
    let Some(label) = with(|state| {
        state
            .apps
            .iter()
            .find(|app| app.id == hash)
            .map(|app| app.label)
    }) else {
        return;
    };
    let (Some(label_before), Some(spoken_before), Some(shown_before)) = (
        word32(home + FIELD_FOCUS_LABEL),
        word32(home + FIELD_SPOKEN_LABEL),
        byte(home + FIELD_SHOW_NAME),
    ) else {
        return;
    };
    *focus_slot() = Some(Focus {
        id: hash,
        label,
        before: [label_before, spoken_before],
        shown_before,
    });
    put32(home + FIELD_FOCUS_LABEL, label);
    put32(home + FIELD_SPOKEN_LABEL, label);
    put8(home + FIELD_SHOW_NAME, 1);
    for offset in [FIELD_FOCUS_LABEL, FIELD_SPOKEN_LABEL, FIELD_SHOW_NAME] {
        notify_held(home + offset);
    }
}

/// The script wrote a home field: while ours has the focus, its name stays.
fn keep_focus(home: usize, offset: usize) {
    if !matches!(
        offset,
        FIELD_FOCUS_LABEL | FIELD_SPOKEN_LABEL | FIELD_SHOW_NAME
    ) {
        return;
    }
    let mut slot = focus_slot();
    let Some(focus) = slot.as_mut() else { return };
    let at = home + offset;
    if offset == FIELD_SHOW_NAME {
        let Some(now) = byte(at).filter(|&shown| shown != 1) else {
            return;
        };
        focus.shown_before = now;
        put8(at, 1);
    } else {
        let Some(now) = word32(at).filter(|&label| label != focus.label) else {
            return;
        };
        focus.before[usize::from(offset == FIELD_SPOKEN_LABEL)] = now;
        put32(at, focus.label);
    }
    drop(slot);
    notify_field(at);
}

// ---- tiles that open a stock app's screen ----------------------------------------------------

/// Where our borrowing tiles stand in the grid, for the peek to read without a lock:
/// (grid index << 32 | our id) and the stock id the tile carries.
static BORROWED: [(AtomicU64, AtomicU32); MOST_APPS] =
    [const { (AtomicU64::new(0), AtomicU32::new(0)) }; MOST_APPS];
/// The bits of [`BORROWED`]'s first word that hold the grid index.
const INDEX_SHIFT: u32 = 32;

/// After a fill: the slots of our borrowing tiles, found by their labels (ours alone).
fn mark_borrowed(grid: &[Tile], apps: &[Ours]) {
    let mut at = 0;
    for app in apps.iter().filter(|app| app.borrow != 0) {
        if let Some(i) = grid
            .iter()
            .position(|tile| tile.label == app.label && tile.id == app.borrow)
            && at < MOST_APPS
        {
            BORROWED[at].1.store(app.borrow, Ordering::Release);
            BORROWED[at].0.store(
                (i as u64) << INDEX_SHIFT | u64::from(app.id),
                Ordering::Release,
            );
            at += 1;
        }
    }
    for slot in &BORROWED[at..] {
        slot.0.store(0, Ordering::Release);
        slot.1.store(0, Ordering::Release);
    }
}

/// A record as we read it: a focus on one of our borrowing tiles carries the stock id the tile
/// has; it becomes our id (the record itself is untouched).
pub(super) fn translate(raw: [u32; 3]) -> [u32; 3] {
    use super::events::{FOCUS as FOCUSED, FOCUS_LOST};
    let [kind, index, hash] = raw;
    if (kind == FOCUSED || kind == FOCUS_LOST) && hash != 0 {
        for (slot, stock) in &BORROWED {
            let value = slot.load(Ordering::Acquire);
            if value != 0
                && (value >> INDEX_SHIFT) as u32 == index
                && stock.load(Ordering::Acquire) == hash
            {
                return [kind, index, value as u32];
            }
        }
    }
    raw
}

// ---- what the client asks for ----------------------------------------------------------------

/// Whether `app` is a tile of the home grid: a stock app or one of ours.
pub(super) fn is_tile(app: u32) -> bool {
    code::STOCK_APPS.contains(&app) || with(|state| state.apps.iter().any(|ours| ours.id == app))
}

/// Whether a launch of `app` opens nothing in the game: a stock app taken, or one of ours
/// without a screen.
pub(super) fn is_taken(app: u32) -> bool {
    app != 0
        && with(|state| {
            state.taken.contains(&app)
                || state
                    .apps
                    .iter()
                    .any(|ours| ours.id == app && ours.borrow == 0)
        })
}

/// Whether the choices in `app`'s screen are the resource's alone (a borrowed Settings screen).
pub(super) fn is_captured(app: u32) -> bool {
    app != 0
        && with(|state| {
            state
                .apps
                .iter()
                .any(|ours| ours.id == app && ours.borrow == SETTINGS)
        })
}

/// The server's key of our app `id`.
pub(super) fn key_of(id: u32) -> Option<u32> {
    if id == 0 {
        return None;
    }
    with(|state| {
        state
            .apps
            .iter()
            .find(|ours| ours.id == id)
            .map(|ours| ours.key)
    })
}

/// The game's id of the server's app `key`: a hash that is no stock app's.
pub fn app_id(key: u32) -> u32 {
    let mut id = crate::ui::list_menu::joaat(&format!("romevi phone app {key}"));
    while id == 0 || code::STOCK_APPS.contains(&id) {
        id = id.wrapping_mul(ID_STEP).wrapping_add(1);
    }
    id
}

/// The stock screen a screen borrows.
fn borrow_of(screen: &Screen) -> u32 {
    match screen {
        Screen::None => 0,
        Screen::Settings { .. } => SETTINGS,
        Screen::Gallery { .. } => GALLERY,
    }
}

/// What the phone shows of the resources from now.
pub(super) fn apply(setup: &Setup) -> Result<(), String> {
    if setup.apps.len() > MOST_APPS
        || [&setup.hidden, &setup.taken, &setup.badges, &setup.disabled]
            .iter()
            .any(|list| list.len() > MOST_STOCK)
    {
        return Err("too many apps".into());
    }
    let mut apps = Vec::with_capacity(setup.apps.len());
    for app in &setup.apps {
        apps.push(ours(app)?);
    }
    for (app, ours) in setup.apps.iter().zip(&apps) {
        screens::set(ours.id, &app.screen)?;
        gallery::set(ours.id, &app.screen)?;
    }
    let ids: Vec<u32> = apps.iter().map(|ours| ours.id).collect();
    screens::keep(&ids);
    gallery::keep(&ids);
    with(|state| {
        state.apps = apps;
        state.hidden = setup.hidden.clone();
        state.taken = setup.taken.clone();
        state.taken.extend(&setup.disabled);
        state.badges = setup.badges.clone();
        state.disabled = setup.disabled.clone();
    });
    Ok(())
}

/// The game's form of one app.
fn ours(app: &App) -> Result<Ours, String> {
    Ok(Ours {
        id: app_id(app.key),
        key: app.key,
        label: text::label(&app.words)?,
        icon_of: app.icon_of,
        picture: app.picture,
        dot: app.dot,
        borrow: borrow_of(&app.screen),
    })
}

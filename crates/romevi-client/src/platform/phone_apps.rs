// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The apps of the game's phone that show something of a server's own (`romevi_session::phone::
//! apps`), between the two that make them: the phone (`crate::world::phone`), which hears what the
//! player does in it and what the server sent for it, and the pages (`crate::pages::phone_apps`),
//! which show the open app on the phone's screen.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use romevi_session::packet::ToServer;

/// The most words kept for the server between two of its sends.
const MOST_WORDS: usize = 64;

#[derive(Default)]
struct Shared {
    /// The apps that show something of their own, by their number.
    apps: BTreeSet<u32>,
    /// The app the player launched, until the pages take it.
    launched: Option<u32>,
    /// The app that is open.
    open: Option<u32>,
    /// The presses of back while one was open, until the pages take them.
    backs: u32,
    /// The pictures the server sent for the phone, by name, as base64 of their PNG.
    pictures: BTreeMap<String, String>,
    words: Vec<ToServer>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
/// Whether there are any such apps: asked for every view the game makes, so without the lock.
static ANY: AtomicBool = AtomicBool::new(false);

/// The state behind the lock.
struct Held(MutexGuard<'static, Option<Shared>>);

impl Held {
    fn state(&mut self) -> &mut Shared {
        self.0.get_or_insert_with(Shared::default)
    }
}

fn held() -> Held {
    Held(SHARED.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The apps that show something of their own from now.
pub(crate) fn set_apps(apps: BTreeSet<u32>) {
    ANY.store(!apps.is_empty(), Ordering::Release);
    held().state().apps = apps;
}

/// Whether the server has any such app.
pub(crate) fn any() -> bool {
    ANY.load(Ordering::Acquire)
}

/// The player launched app `app`: when it is one of these, it opens.
pub(crate) fn launch(app: u32) {
    let mut held = held();
    let state = held.state();
    if state.apps.contains(&app) {
        state.launched = Some(app);
    }
}

/// The app launched since the last call.
pub(crate) fn take_launched() -> Option<u32> {
    held().state().launched.take()
}

/// The app open from now, or none.
pub(crate) fn set_open(app: Option<u32>) {
    let mut held = held();
    let state = held.state();
    state.open = app;
    state.backs = 0;
}

/// Whether one of these apps is open: what the player does in the phone is the app's.
pub(crate) fn is_open() -> bool {
    held().state().open.is_some()
}

/// The player pressed back `times` times.
pub(crate) fn pressed_back(times: u32) {
    let mut held = held();
    let state = held.state();
    if state.open.is_some() {
        state.backs = state.backs.saturating_add(times);
    }
}

/// Whether the player holds Escape while a page has the keyboard.
static ESCAPE_HELD: AtomicBool = AtomicBool::new(false);

/// The player holds Escape while a page has the keyboard, or lets go of it.
pub(crate) fn holds_escape(held: bool) {
    ESCAPE_HELD.store(held, Ordering::Release);
}

/// Whether the player holds Escape while a page has the keyboard.
pub(crate) fn escape_held() -> bool {
    ESCAPE_HELD.load(Ordering::Acquire)
}

/// The presses of back since the last call.
pub(crate) fn take_backs() -> u32 {
    std::mem::take(&mut held().state().backs)
}

/// A picture the server sent for the phone, as base64 of its PNG.
pub(crate) fn keep_picture(name: &str, png: &str) {
    let mut held = held();
    let state = held.state();
    if state.pictures.len() < romevi_session::phone::MAX_PICTURES
        || state.pictures.contains_key(name)
    {
        state.pictures.insert(name.to_owned(), png.to_owned());
    }
}

/// The picture `name`, as base64 of its PNG.
pub(crate) fn picture(name: &str) -> Option<String> {
    held().state().pictures.get(name).cloned()
}

/// A word for the server.
pub(crate) fn say(word: ToServer) {
    let mut held = held();
    let state = held.state();
    if state.words.len() < MOST_WORDS {
        state.words.push(word);
    }
}

/// The words for the server since the last call.
pub(crate) fn take_words() -> Vec<ToServer> {
    std::mem::take(&mut held().state().words)
}

/// The session ended: the next server says again what there is.
pub(crate) fn clear() {
    ANY.store(false, Ordering::Release);
    *held().state() = Shared::default();
}

/// Whether anything of a server's is still here.
pub(crate) fn holds() -> bool {
    let mut held = held();
    let state = held.state();
    !state.apps.is_empty() || state.open.is_some() || !state.pictures.is_empty()
}

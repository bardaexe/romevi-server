// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Resources' texts on this player's screen, in the game's own fonts (the in-game `ScreenText`):
//! kept here by resource and name, given by the Lua runtime's bridge ([`calls`]), and drawn every
//! frame ([`draw`]) from the fonts `romevi_game::ui::screen_text` reads while the game starts. A
//! resource's texts go when it stops; every resource's when the session is taken back or the
//! player leaves the server.

mod calls;
mod draw;
mod options;

use std::sync::Mutex;

use romevi_game::ui::screen_text::Texts;
use serde_json::Value;

pub(crate) use draw::{draw_now, draw_sprite, tick};

/// The texts, and what the log was last told of letters left out.
struct Screen {
    texts: Texts,
    told: draw::Told,
}

static SCREEN: Mutex<Screen> = Mutex::new(Screen {
    texts: Texts::new(),
    told: draw::Told::new(),
});

fn screen() -> std::sync::MutexGuard<'static, Screen> {
    SCREEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The bridge's call `which` for `resource`'s in-game code, with `args`: its results, or why
/// not.
pub(crate) fn call(resource: &str, which: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let fonts = romevi_game::ui::screen_text::fonts();
    let possible = romevi_game::ui::screen_text::possible();
    calls::call(&mut screen().texts, resource, which, args, possible, fonts)
}

/// `resource` stopped: its texts go.
pub(crate) fn forget(resource: &str) {
    screen().texts.remove_all(resource);
}

/// Every resource's texts go: the session was taken back, or the player leaves the server.
pub(crate) fn clear() {
    screen().texts.clear();
}

/// Whether any text of a server is kept.
pub(crate) fn holds() -> bool {
    !screen().texts.is_empty()
}

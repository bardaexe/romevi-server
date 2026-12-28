// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the game phone's own screen shows a resource's page (`dui:SetOnPhone`), as the rest
//! of the framework reads it. The pages' drawing (`crate::pages::compose`) decides, each frame;
//! the phone (`crate::world::phone`) holds the stock phone under the page while it does, so an
//! app the player cannot see does not open. The page's resource may keep one stock app selected
//! under it (`dui:SetPhoneApp`) and let the player's next launch open it (`dui:OpenPhoneApp`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use romevi_session::phone::STOCK_APPS;

/// Whether a page is on the phone's screen now.
static PAGE: AtomicBool = AtomicBool::new(false);
/// The stock app kept under the page: its place in [`STOCK_APPS`] plus one (0: none).
static APP: AtomicUsize = AtomicUsize::new(0);
/// The player's next launch opens the kept app; taken by the phone once.
static OPEN: AtomicBool = AtomicBool::new(false);
/// The phone is in the player's hand, as its script says.
static OUT: AtomicBool = AtomicBool::new(false);
/// A view the game made of the phone's screen is made on the page's picture.
static SEEN: AtomicBool = AtomicBool::new(false);

/// The phone is in the player's hand from now, or put away.
pub(crate) fn set_out(out: bool) {
    OUT.store(out, Ordering::Release);
}

/// Whether the phone is in the player's hand.
pub(crate) fn out() -> bool {
    OUT.load(Ordering::Acquire)
}

/// Whether the game's own view of the phone's screen shows the page now.
pub(crate) fn set_seen(seen: bool) {
    SEEN.store(seen, Ordering::Release);
}

/// Whether the player sees the page on the phone in their hand.
pub(crate) fn seen() -> bool {
    SEEN.load(Ordering::Acquire)
}

/// A page is on the phone's screen from now (true), or the screen is the game's (false).
pub(crate) fn set(on: bool) {
    PAGE.store(on, Ordering::Release);
}

/// Whether a page is on the phone's screen.
pub(crate) fn page() -> bool {
    PAGE.load(Ordering::Acquire)
}

/// The stock app kept selected under the page, by ROME VI's word for it, or none. A word that is
/// not a stock app's keeps none.
pub(crate) fn set_app(word: Option<&str>) {
    let at = word
        .and_then(|word| STOCK_APPS.iter().position(|stock| *stock == word))
        .map_or(0, |at| at + 1);
    APP.store(at, Ordering::Release);
    if at == 0 {
        OPEN.store(false, Ordering::Release);
    }
}

/// The stock app kept selected under the page, if any.
pub(crate) fn app() -> Option<&'static str> {
    let at = APP.load(Ordering::Acquire);
    at.checked_sub(1).and_then(|at| STOCK_APPS.get(at).copied())
}

/// The player's next launch opens the kept app.
pub(crate) fn open_app() {
    if app().is_some() {
        OPEN.store(true, Ordering::Release);
    }
}

/// Whether the kept app was let open since the last call.
pub(crate) fn take_open() -> bool {
    OPEN.swap(false, Ordering::AcqRel)
}

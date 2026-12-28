// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The stock phone under a resource's page on the phone's screen (`dui:SetOnPhone`).
//!
//! While a page is on the phone's screen, the stock phone under it opens nothing the player
//! cannot see: every record of the channel is cleared before the game's script reads it, but
//! the ones that move the focus (the home screen's script lets the phone be put away only once
//! it was told which tile has it) and the one that puts the phone away ([`EXIT`]). While the
//! page is an app's of a resource ([`Hold::back`]) that one is a press of back for the app: it is
//! counted ([`take_backs`]) and cleared, and the client says when the phone goes home. A resource may keep one stock app selected
//! under the page ([`Hold::app`], `dui:SetPhoneApp`): every focus on the home grid names that
//! app, so the hidden home screen always has it selected, and the player's next launch (Enter)
//! opens it once the resource lets it ([`let_open`], `dui:OpenPhoneApp`). While that app is
//! open (the stock camera, say) nothing is held back, until it goes back to the home screen or
//! the phone is put away.
//!
//! Derived from FasterMP's `mods/sixm/src/game_phone.rs` (commit `b13277b6`, its `NATIVE_APP`,
//! `NATIVE_GO` and `NATIVE_OPEN` and the records they change in `seen`), in ROME VI's form:
//! [`step`] decides, [`apply`] keeps the state. The owner allowed editing the ported phone
//! files for this. Needs an in-game check: that the home grid's focus record may name the kept
//! app at its place among [`code::STOCK_APPS`] whatever the grid shows.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::code;
use super::events::{ACTION, EXIT, FOCUS, FOCUS_LOST, LAUNCH, Seen};

/// What the client holds under the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    /// A page is on the phone's screen.
    pub page: bool,
    /// The stock app kept selected under it, by its tile id (0: none).
    pub app: u32,
    /// The page is an app's of a resource: putting the phone away is a press of back for it.
    pub back: bool,
}

/// The state between records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Under {
    pub hold: Hold,
    /// The player's next launch opens the kept app.
    pub go: bool,
    /// The kept app is open: nothing is held back.
    pub open: bool,
}

/// What [`step`] decided about a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Step {
    /// The record as the script is to read it.
    pub raw: [u32; 3],
    /// Its type is cleared: the script does nothing with it.
    pub clear: bool,
    /// It was a press of back for the app whose page is on the screen.
    pub back: bool,
    pub under: Under,
}

/// One record of the channel under the page, with the phone as it was before it (`seen`).
pub(super) fn step(under: Under, seen: Seen, raw: [u32; 3]) -> Step {
    let mut next = under;
    let [kind, _, hash] = raw;
    let exit = kind == ACTION && hash == EXIT;
    if exit && under.hold.page && under.hold.back {
        return Step {
            raw,
            clear: true,
            back: true,
            under: next,
        };
    }
    if exit {
        next.go = false;
        next.open = false;
    }
    if !under.hold.page || under.open || exit || kind == 0 {
        return Step {
            raw,
            clear: false,
            back: false,
            under: next,
        };
    }
    let app = under.hold.app;
    let slot = code::STOCK_APPS.iter().position(|stock| *stock == app);
    match (kind, slot) {
        // A focus on the home grid names the kept app, at its place.
        (FOCUS, Some(slot)) if app != 0 && !seen.in_app => Step {
            raw: [FOCUS, slot as u32, app],
            clear: false,
            back: false,
            under: next,
        },
        // The launch the resource let through opens it.
        (ACTION, Some(_)) if app != 0 && hash == LAUNCH && under.go => {
            next.go = false;
            next.open = true;
            Step {
                raw,
                clear: false,
                back: false,
                under: next,
            }
        }
        // Where the focus goes opens nothing.
        _ => Step {
            raw,
            clear: !matches!(kind, FOCUS | FOCUS_LOST),
            back: false,
            under: next,
        },
    }
}

static PAGE: AtomicBool = AtomicBool::new(false);
static APP: AtomicU32 = AtomicU32::new(0);
static GO: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
static BACK: AtomicBool = AtomicBool::new(false);
/// The presses of back the client has not taken yet.
static BACKS: AtomicU32 = AtomicU32::new(0);

fn current() -> Under {
    Under {
        hold: Hold {
            page: PAGE.load(Ordering::Acquire),
            app: APP.load(Ordering::Acquire),
            back: BACK.load(Ordering::Acquire),
        },
        go: GO.load(Ordering::Acquire),
        open: OPEN.load(Ordering::Acquire),
    }
}

fn store(under: Under) {
    PAGE.store(under.hold.page, Ordering::Release);
    APP.store(under.hold.app, Ordering::Release);
    BACK.store(under.hold.back, Ordering::Release);
    GO.store(under.go, Ordering::Release);
    OPEN.store(under.open, Ordering::Release);
}

/// The client's hold, once a frame. Another app, or no page, drops a launch let through; with
/// no page, the kept app is no longer open as far as this goes.
pub fn hold(hold: Hold) {
    let mut under = current();
    if under.hold != hold {
        under.go = false;
        if !hold.page || hold.app != under.hold.app {
            under.open = false;
        }
        if !hold.back {
            BACKS.store(0, Ordering::Release);
        }
        under.hold = hold;
        store(under);
    }
}

/// The player's next launch opens the kept app (`dui:OpenPhoneApp`); nothing without one.
pub fn let_open() {
    let under = current();
    if under.hold.page && under.hold.app != 0 {
        GO.store(true, Ordering::Release);
    }
}

/// How often the player pressed back for the app whose page is on the screen, since the last call.
pub fn take_backs() -> u32 {
    BACKS.swap(0, Ordering::AcqRel)
}

/// Whether the kept app is open under the page now.
pub fn app_open() -> bool {
    OPEN.load(Ordering::Acquire)
}

/// A record before it is classified, on the game's thread with the UI lock held (from
/// `events::seen`): the record to read and whether to clear it.
pub(super) fn record(seen: Seen, raw: [u32; 3]) -> ([u32; 3], bool) {
    let before = current();
    if !before.hold.page && !before.open {
        return (raw, false);
    }
    let decided = step(before, seen, raw);
    if decided.back {
        BACKS.fetch_add(1, Ordering::AcqRel);
    }
    if decided.under != before {
        GO.store(decided.under.go, Ordering::Release);
        OPEN.store(decided.under.open, Ordering::Release);
    }
    (decided.raw, decided.clear)
}

/// After a record: the kept app that went back to the home screen is held back again.
pub(super) fn after(before: Seen, after: Seen) {
    if OPEN.load(Ordering::Acquire) && before.in_app && !after.in_app {
        OPEN.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAMERA: u32 = 0x2558_4DB6;
    const WEATHER: u32 = 0x5E18_DE2B;

    fn home() -> Seen {
        Seen::default()
    }

    fn held(app: u32) -> Under {
        Under {
            hold: Hold {
                page: true,
                app,
                back: false,
            },
            ..Under::default()
        }
    }

    #[test]
    fn under_a_page_only_putting_the_phone_away_goes_on() {
        let under = held(0);
        let launch = step(under, home(), [ACTION, 0, LAUNCH]);
        assert!(launch.clear);
        // The home screen lets the phone be put away once it knows the tile that has the focus.
        for kind in [FOCUS, FOCUS_LOST] {
            let focus = step(under, home(), [kind, 9, WEATHER]);
            assert_eq!((focus.raw, focus.clear), ([kind, 9, WEATHER], false));
        }
        let exit = step(under, home(), [ACTION, 0, EXIT]);
        assert!(!exit.clear);
        // No page: every record as it was.
        let free = step(Under::default(), home(), [ACTION, 0, LAUNCH]);
        assert!(!free.clear);
    }

    #[test]
    fn with_an_apps_page_putting_the_phone_away_is_back() {
        let mut under = held(0);
        under.hold.back = true;
        let exit = step(under, home(), [ACTION, 0, EXIT]);
        assert!(exit.back && exit.clear);
        let launch = step(under, home(), [ACTION, 0, LAUNCH]);
        assert!(launch.clear && !launch.back);
        // The page gone: the phone goes away as ever.
        under.hold.page = false;
        let exit = step(under, home(), [ACTION, 0, EXIT]);
        assert!(!exit.back && !exit.clear);
    }

    #[test]
    fn the_kept_app_stays_selected_and_opens_once_let_through() {
        let under = held(CAMERA);
        let slot = code::STOCK_APPS.iter().position(|a| *a == CAMERA).unwrap() as u32;
        let focus = step(under, home(), [FOCUS, 9, WEATHER]);
        assert_eq!((focus.raw, focus.clear), ([FOCUS, slot, CAMERA], false));
        // Enter before the resource lets it: held back.
        assert!(step(under, home(), [ACTION, 0, LAUNCH]).clear);
        let armed = Under { go: true, ..under };
        let launch = step(armed, home(), [ACTION, 0, LAUNCH]);
        assert!(!launch.clear);
        assert!(launch.under.open && !launch.under.go);
        // Open: nothing is held back, until the phone is put away.
        let inside = step(launch.under, home(), [FOCUS, 2, 0x1234]);
        assert!(!inside.clear);
        let away = step(launch.under, home(), [ACTION, 0, EXIT]);
        assert!(!away.under.open);
    }
}

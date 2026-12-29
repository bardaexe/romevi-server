// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DUI on the game phone's own screen (`dui:SetOnPhone`): one at a time, the newest of the
//! resource's in-game functions; `crate::pages::compose` draws it into the phone's screen. The page
//! of a phone app that is open ([`open_app`], `crate::pages::phone_apps`) goes before it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use romevi_nui::ipc::PHONE_VIEW;
use romevi_session::nui::dui::{PHONE_SCREEN, Picture};
use romevi_session::packet::Page;

use super::{Memory, duis};

/// The pictures a second of an app's page: the phone's own screen moves no faster.
const APP_FPS: u32 = 30;

/// The page of the app open in the phone, on its screen from now; on its side with `turned`.
pub(crate) fn open_app(resource: String, page: String, turned: bool) {
    let (width, height) = PHONE_SCREEN;
    let picture = Picture {
        width,
        height,
        transparent: false,
        fps: APP_FPS,
    };
    super::make(PHONE_VIEW, (resource, page), picture, turned);
}

/// The app is closed: its page goes.
pub(crate) fn close_app() {
    super::delete(PHONE_VIEW);
}

/// Whether the open app's page is there and answers.
pub(crate) fn app_answers() -> bool {
    duis().get(&PHONE_VIEW).is_some_and(|dui| !dui.held)
}

/// The DUI on the phone's screen, 0 for none (DUIs count from 1).
static ON_PHONE: AtomicU32 = AtomicU32::new(0);

/// What an in-game function said about the phone's screen: `dui:SetOnPhone`,
/// `dui:SetPhoneApp` or `dui:OpenPhoneApp`.
pub(crate) fn phone_page(page: Page) {
    match page {
        Page::DuiPhone { id, on } => phone(id, on),
        Page::DuiPhoneApp { id, app } => phone_app(id, app.as_deref()),
        Page::DuiPhoneOpen { id } => phone_open(id),
        _ => {}
    }
}

/// DUI `id` on the phone's screen (`on`; it replaces the one there), or off it.
fn phone(id: u32, on: bool) {
    if on && duis().contains_key(&id) {
        ON_PHONE.store(id, Ordering::Release);
    } else if !on {
        deleted(id);
    }
}

/// DUI `id` is off the phone's screen (it is going, or was taken off): the stock app it kept
/// under the screen goes with it.
pub(super) fn deleted(id: u32) {
    if ON_PHONE
        .compare_exchange(id, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        crate::platform::phone_screen::set_app(None);
    }
}

/// `dui:SetPhoneApp`: the stock app DUI `id` keeps under the phone's screen, while it is there.
fn phone_app(id: u32, app: Option<&str>) {
    if ON_PHONE.load(Ordering::Acquire) == id {
        crate::platform::phone_screen::set_app(app);
    }
}

/// `dui:OpenPhoneApp`: the player's next launch opens the stock app DUI `id` keeps there.
fn phone_open(id: u32) {
    if ON_PHONE.load(Ordering::Acquire) == id {
        crate::platform::phone_screen::open_app();
    }
}

/// Whether DUI `id` is on the phone's screen, or the page of an app of it.
pub(super) fn is_on(id: u32) -> bool {
    id == PHONE_VIEW || ON_PHONE.load(Ordering::Acquire) == id
}

/// The memory of the page on the phone's screen, if one is and it answers: the open app's, else
/// the DUI's.
pub(crate) fn on_phone() -> Option<Arc<Memory>> {
    let id = ON_PHONE.load(Ordering::Acquire);
    let duis = duis();
    [PHONE_VIEW, id]
        .into_iter()
        .filter_map(|id| duis.get(&id))
        .find(|dui| !dui.held)
        .map(|dui| Arc::clone(&dui.memory))
}

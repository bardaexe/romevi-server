// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stock phone under a resource's page on the phone's screen (`dui:SetOnPhone`,
//! `crate::platform::phone_screen`): its apps are taken but the one the page keeps there
//! (`dui:SetPhoneApp`), and the game's phone holds back what the player does in it
//! (`romevi_game::phone::hold`), opening the kept app at the player's next launch once the page
//! let it (`dui:OpenPhoneApp`).

use romevi_session::phone::Setup;

use super::convert;

/// The setup the game's phone is to show, once a frame: `wanted` as the server sent it, or held
/// under the page while one is on the phone's screen.
pub(super) fn held(wanted: Option<Setup>) -> Option<Setup> {
    // An app of a resource's that is open has the phone to itself, and its back is its own.
    let back = crate::platform::phone_apps::is_open();
    let page = back || crate::platform::phone_screen::page();
    let kept = crate::platform::phone_screen::app().filter(|_| page && !back);
    let app = kept.and_then(convert::stock_id).unwrap_or(0);
    romevi_game::phone::hold(romevi_game::phone::Hold { page, app, back });
    if crate::platform::phone_screen::take_open() {
        romevi_game::phone::let_open();
    }
    wanted.map(|setup| {
        if page {
            convert::under_page(&setup, kept)
        } else {
            setup
        }
    })
}

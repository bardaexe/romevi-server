// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Game entry of the game's own pause menu (save, load, new game, exit game) is not there while
//! this player is on a server: none of it is a server's. In single player, and once the player
//! has left, the menu has it as always ([`romevi_game::ui::pause::game_entry`]).

use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_game::ui::pause::game_entry::{self, News};

use crate::platform::session::FrameView;

/// What the log was last told.
static TOLD: Mutex<Option<News>> = Mutex::new(None);

/// While the framework attaches, after the pause menu's hooks.
pub(crate) fn install(image: &Image) {
    match game_entry::install(image) {
        Ok(()) => tracing::info!("pause menu: the Game entry can be left out on a server"),
        Err(why) => {
            tracing::warn!("pause menu: the Game entry stays there on a server too: {why}");
        }
    }
}

/// Each frame: the entry is left out from the server's giving this player a seat until they are off
/// it, and the log says what came of it.
pub(super) fn tick(view: &FrameView) {
    game_entry::leave_out(view.me.is_some());
    let Some(news) = game_entry::news() else {
        return;
    };
    let Ok(mut told) = TOLD.lock() else { return };
    if *told == Some(news) {
        return;
    }
    *told = Some(news);
    match news {
        News::LeftOut => tracing::info!("pause menu: opened on the server without its Game entry"),
        News::AnotherList => tracing::warn!(
            "pause menu: the Game entry is not where it is expected; it stays there on the server"
        ),
        News::NoStage => tracing::warn!(
            "pause menu: its page was not on screen yet; the Game entry stays there on the server"
        ),
    }
}

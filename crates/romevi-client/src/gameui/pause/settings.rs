// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's Settings screen, which has the resources' pages as tabs.

use romevi_game::ui::pause::model::View;
use romevi_game::ui::pause::pages;

use super::tabs::Menu;
use crate::game::{Game, native};

/// The game's Settings screen.
pub(super) struct Settings<'g, 'a> {
    pub game: &'g Game<'a>,
}

impl Menu for Settings<'_, '_> {
    fn write(&mut self, tab: usize, view: &View) -> u32 {
        pages::write(tab, view)
    }

    fn show(&mut self, tabs: &[usize]) {
        pages::show(tabs);
    }

    fn rebuild(&mut self) {
        pages::rebuild();
    }

    fn close(&mut self) {
        self.game.run(native!("_CLOSE_ALL_UIAPPS"), &[]);
    }
}

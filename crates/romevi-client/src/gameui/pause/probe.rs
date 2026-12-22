// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pause menu's development probe (`romevi_game::ui::pause::probe`): its setting read and its
//! hooks put in at attach, and its lines written to `framework.log` each frame. Off unless the
//! game's environment has the probe's variable; the launcher never sets it.

use std::sync::Mutex;
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::ui::pause::probe::{self, Setting, Watch};

use crate::game::Game;
use crate::platform::settings;

/// The probe while it is on.
static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// Read the setting and put the hooks in. Called while the runtime attaches the framework.
pub(crate) fn install(image: &Image) {
    let Some(value) = settings::text(probe::ENV) else {
        return;
    };
    let setting = Setting::parse(&value);
    if !setting.ignored.is_empty() {
        tracing::warn!(
            "pause probe: ignored {:?} in {}",
            setting.ignored,
            probe::ENV
        );
    }
    if !setting.on {
        return;
    }
    let told = format!(
        "a tab of ours {}, that tab alone {}, Settings opened from play {}",
        setting.tab, setting.only, setting.open
    );
    // SAFETY: called from attach, before any game thread runs.
    match unsafe { probe::install(image, setting) } {
        Ok(()) => {
            tracing::warn!("pause probe on ({}): {told}", probe::ENV);
            if let Ok(mut watch) = WATCH.lock() {
                *watch = Some(Watch::default());
            }
        }
        Err(why) => tracing::warn!("pause probe: not started: {why}"),
    }
}

/// Once a frame on the game's thread: the probe's steps, and its lines to the log.
pub(crate) fn tick(game: &Game, in_world: bool) {
    let Ok(mut watch) = WATCH.lock() else { return };
    let Some(watch) = watch.as_mut() else { return };
    let image = game.image();
    let in_play = in_world && image.native_ui() == 0;
    // SAFETY: on the framework's script thread, inside its scope (the features' tick).
    for line in unsafe { watch.tick(image, in_play, Instant::now()) } {
        tracing::info!("pause probe: {line}");
    }
}

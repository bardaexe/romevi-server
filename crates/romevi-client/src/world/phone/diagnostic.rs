// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Contacts diagnostic: behind the launcher's developer switch
//! [`crate::platform::settings::PHONE_CONTACTS_DIAGNOSTIC`], the stock Contacts app is left to
//! the game, and each time it opens `framework.log` gets who the player is to the game (the
//! character hash, whether the game mode uses an avatar), their model and the phone's state, then
//! a line each second for [`WATCH`] saying the game still runs. A log that ends within that time
//! after the first line points at the Contacts app; the runtime's crash report has the address.
//! Nothing in the game is changed by it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::game::{Game, native};

/// How long after Contacts opened the log says the game still runs.
const WATCH: Duration = Duration::from_secs(5);
/// How often within [`WATCH`].
const EVERY: Duration = Duration::from_secs(1);

/// When Contacts last opened, and when the last line was written.
static OPENED: Mutex<Option<(Instant, Instant)>> = Mutex::new(None);

/// Whether the developer switch is on.
pub(super) fn on() -> bool {
    crate::platform::settings::switch(crate::platform::settings::PHONE_CONTACTS_DIAGNOSTIC)
}

/// Contacts opened: who the player is to the game, at once.
pub(super) fn opened(game: &Game, phone_state: i32) {
    let player = game.int(native!("PLAYER_ID"), &[]).unwrap_or(0);
    let ped = game
        .call(native!("PLAYER_PED_ID"), &[])
        .and_then(|v| v.into_iter().next());
    let character = game.int(native!("VI_GET_PLAYER_CHARACTER_HASH"), &[json!(player)]);
    let avatar = game.bool(native!("_IS_CURRENT_GAME_MODE_USING_AVATAR"), &[]);
    let model = ped.and_then(|ped| game.int(native!("GET_ENTITY_MODEL"), &[ped]));
    tracing::warn!(
        "phone diagnostic: Contacts opened: character hash {:08X}, avatar game mode {avatar}, model {:08X}, phone state {phone_state}",
        character.unwrap_or(0) as u32,
        model.unwrap_or(0) as u32,
    );
    let now = Instant::now();
    *OPENED.lock().unwrap_or_else(|p| p.into_inner()) = Some((now, now));
}

/// Once a frame: a line each second within [`WATCH`] of Contacts opening.
pub(super) fn tick() {
    let mut opened = OPENED.lock().unwrap_or_else(|p| p.into_inner());
    let Some((at, last)) = *opened else { return };
    let now = Instant::now();
    let since = now.saturating_duration_since(at);
    if since > WATCH {
        tracing::warn!(
            "phone diagnostic: the game still runs {} s after Contacts opened",
            WATCH.as_secs()
        );
        *opened = None;
    } else if now.saturating_duration_since(last) >= EVERY {
        tracing::info!(
            "phone diagnostic: {} ms since Contacts opened",
            since.as_millis()
        );
        *opened = Some((at, now));
    }
}

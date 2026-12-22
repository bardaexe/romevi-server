// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the player's own game settings do not decide on a server, while this game is in the
//! server's world:
//!
//! - reduced vehicle damage is the server's `reduced_vehicle_damage` game system, off unless it
//!   is turned on ([`romevi_game::reduced_damage`]);
//! - the kill shot and vehicle crash cameras never play ([`romevi_game::shot_cameras`]);
//! - the three rows of the game's Settings screen that would set these are left out
//!   ([`romevi_game::ui::settings_rows`]).
//!
//! The player's settings are never written: off a server each is the game's own again, as the
//! player left it.

use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_game::reduced_damage::{self, Says};
use romevi_game::{shot_cameras, ui::settings_rows};
use romevi_session::features::Features;

use crate::platform::session::FrameView;

/// The game system's name.
pub(super) const REDUCED_DAMAGE: &str = "reduced_vehicle_damage";

/// What was last told in the log.
static TOLD: Mutex<Option<Says>> = Mutex::new(None);

/// Who says whether reduced damage applies: the player off a server; on one, the server, and
/// "never" until its features arrive.
fn says(on_server: bool, features: Option<&Features>) -> Says {
    if !on_server {
        Says::Player
    } else if features.is_some_and(|features| features.system(REDUCED_DAMAGE)) {
        Says::Always
    } else {
        Says::Never
    }
}

/// The log's line when `says` is new; none for the game's own before any server.
fn line(says: Says, told: Option<Says>) -> Option<&'static str> {
    if told == Some(says) || (told.is_none() && says == Says::Player) {
        return None;
    }
    Some(match says {
        Says::Player => {
            "game settings: reduced vehicle damage, the kill shot camera and the crash camera are the player's own again"
        }
        Says::Never => {
            "game settings: on the server, reduced vehicle damage is off and no kill shot or crash camera plays, whatever the player chose"
        }
        Says::Always => {
            "game settings: on the server, reduced vehicle damage is on and no kill shot or crash camera plays, whatever the player chose"
        }
    })
}

/// Put the three parts' calls in place while the framework attaches, and tell which are not in.
pub(crate) fn install(image: &Image) {
    let rows = ("settings rows", settings_rows::install(image));
    let damage = ("reduced vehicle damage", reduced_damage::install(image));
    let parts = shot_cameras::install(image)
        .into_iter()
        .chain([rows, damage]);
    for (name, code) in parts {
        if code == 0 {
            tracing::info!("game settings hook {name}: in");
        } else {
            tracing::warn!(
                "game settings hook {name}: not in on this build (the runtime answered {code}); there the player's own setting counts on a server too"
            );
        }
    }
}

/// Each frame: says who decides.
pub(super) fn tick(view: &FrameView) {
    let on_server = view.me.is_some() && view.in_world;
    let says = says(on_server, crate::platform::features::current().as_ref());
    reduced_damage::set(says);
    shot_cameras::hold_off(on_server);
    settings_rows::leave_out(on_server);
    let Ok(mut told) = TOLD.lock() else { return };
    if let Some(line) = line(says, *told) {
        tracing::info!("{line}");
        *told = Some(says);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(on: Option<bool>) -> Features {
        let mut features = Features::default();
        if let Some(on) = on {
            features.systems.insert(REDUCED_DAMAGE.to_owned(), on);
        }
        features
    }

    #[test]
    fn the_server_says_and_the_player_only_off_it() {
        let (on, off, unnamed) = (features(Some(true)), features(Some(false)), features(None));
        assert_eq!(says(false, Some(&on)), Says::Player);
        assert_eq!(says(true, Some(&on)), Says::Always);
        assert_eq!(says(true, Some(&off)), Says::Never);
        assert_eq!(says(true, Some(&unnamed)), Says::Never, "off by default");
        assert_eq!(says(true, None), Says::Never, "before the server's word");
    }

    #[test]
    fn a_change_is_told_once() {
        assert_eq!(line(Says::Player, None), None, "never on a server");
        assert!(line(Says::Never, None).is_some());
        assert_eq!(line(Says::Never, Some(Says::Never)), None);
        assert!(line(Says::Always, Some(Says::Never)).is_some());
        assert!(line(Says::Player, Some(Says::Always)).is_some());
    }
}

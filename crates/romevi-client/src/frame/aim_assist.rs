// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's aim help while this game is in a server's world: none, the player's own at the
//! server's strength, or one of the game's presets at that strength, as the server says
//! ([`Features::aim_help`]). Here are the strength, the lock's added time and the bending of shots
//! ([`romevi_game::aim_assist`]); the lock-on mode is forced by the systems' step
//! (`crate::world::systems`). A server that says nothing of it, and single player, leave the
//! player's own help. The player's settings are never written.

use std::sync::Mutex;

use romevi_game::aim_assist::{self, Parts, Says};
use romevi_game::image::Image;
use romevi_session::features::Features;
use romevi_session::features::aim::{AimHelp, FULL_STRENGTH, MODES};

use crate::platform::session::FrameView;
use crate::world::systems::aim_mode_refused;

/// What was last told in the log.
static TOLD: Mutex<AimHelp> = Mutex::new(AimHelp::Untouched);

/// The help this game has now: the player's own off a server and until its features arrive.
fn help(on_server: bool, features: Option<&Features>) -> AimHelp {
    features
        .filter(|_| on_server)
        .map_or(AimHelp::Untouched, Features::aim_help)
}

/// `help` as the replaced calls take it.
fn says(help: AimHelp) -> Says {
    match help {
        AimHelp::Untouched => Says::Player,
        AimHelp::Off => Says::Off,
        AimHelp::Player { strength } if strength >= FULL_STRENGTH => Says::Player,
        AimHelp::Player { strength } => Says::Scaled(strength),
        AimHelp::Preset { strength, .. } => Says::Preset(strength),
    }
}

/// Whether the player's own settings for it count for nothing: the server decides, and this game
/// carries it out (`parts` in, the mode not refused). Only then are their rows left out.
fn decided(help: AimHelp, parts: Parts, mode_refused: bool) -> bool {
    matches!(help, AimHelp::Off | AimHelp::Preset { .. })
        && parts.strength
        && parts.lock_time
        && !mode_refused
}

/// Whether the rows of the player's aim help are left out of the game's Settings screen.
pub(super) fn decided_here(on_server: bool, features: Option<&Features>) -> bool {
    let help = help(on_server, features);
    decided(help, aim_assist::parts(), aim_mode_refused())
}

/// What `help` asks for that this game cannot do, for the log: empty when it does all of it.
fn left_undone(help: AimHelp, parts: Parts) -> String {
    let says = says(help);
    let server = matches!(says, Says::Off | Says::Preset(_));
    let undone: Vec<&str> = [
        ("the strength", says != Says::Player && !parts.strength),
        ("the lock's time", server && !parts.lock_time),
        ("the bending of shots", says == Says::Off && !parts.bending),
    ]
    .into_iter()
    .filter_map(|(what, undone)| undone.then_some(what))
    .collect();
    if undone.is_empty() {
        String::new()
    } else {
        format!(
            "; NOT carried out in this game, whose calls could not be replaced: {}",
            undone.join(", ")
        )
    }
}

/// The log's line when `help` is new.
fn line(help: AimHelp, told: AimHelp, parts: Parts) -> Option<String> {
    if help == told {
        return None;
    }
    let state = match help {
        AimHelp::Untouched => "the player's own again".to_owned(),
        AimHelp::Off => "off on this server".to_owned(),
        AimHelp::Player { strength } => format!("the player's own at {strength} %"),
        AimHelp::Preset { mode, strength } => {
            let name = MODES
                .iter()
                .find(|(_, known)| *known == mode)
                .map_or("unknown", |(name, _)| name);
            format!("{name} at {strength} %")
        }
    };
    Some(format!("aim assist: {state}{}", left_undone(help, parts)))
}

/// Put the calls in place while the framework attaches, and tell which are not in.
pub(crate) fn install(image: &Image) {
    for (name, code) in aim_assist::install(image) {
        if code == 0 {
            tracing::info!("aim assist hook {name}: in");
        } else {
            tracing::warn!(
                "aim assist hook {name}: not in on this build (the answer was {code}); there the game's own help stays on a server too"
            );
        }
    }
}

/// Each frame: says who decides.
pub(super) fn tick(view: &FrameView) {
    let on_server = view.me.is_some() && view.in_world;
    let features = crate::platform::features::current();
    let help = help(on_server, features.as_ref());
    aim_assist::set(says(help));
    let Ok(mut told) = TOLD.lock() else { return };
    if let Some(line) = line(help, *told, aim_assist::parts()) {
        tracing::info!("{line}");
        *told = help;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::features::aim::{AIM_ASSIST, AimAssist};

    const ALL: Parts = Parts {
        strength: true,
        lock_time: true,
        bending: true,
    };

    fn features(on: bool, preset: &str, strength: u8) -> Features {
        let mut features = Features::default();
        features.systems.insert(AIM_ASSIST.to_owned(), on);
        features.aim_assist = Some(AimAssist {
            preset: preset.to_owned(),
            strength,
        });
        features
    }

    #[test]
    fn the_server_says_and_the_player_off_it() {
        let ask = |on_server, features: Option<&Features>| says(help(on_server, features));
        let off = features(false, "player", 100);
        assert_eq!(ask(false, Some(&off)), Says::Player, "single player");
        assert_eq!(ask(true, None), Says::Player, "before the server's word");
        let older = Features::default();
        assert_eq!(ask(true, Some(&older)), Says::Player, "an older server");
        assert_eq!(ask(true, Some(&off)), Says::Off);
        for (preset, strength, expected) in [
            ("player", 100, Says::Player),
            ("player", 30, Says::Scaled(30)),
            ("assisted_full", 50, Says::Preset(50)),
            ("free_aim", 0, Says::Preset(0)),
            ("of a later game", 50, Says::Off),
        ] {
            let on = features(true, preset, strength);
            assert_eq!(ask(true, Some(&on)), expected, "{preset}");
        }
    }

    #[test]
    fn the_rows_go_only_while_the_player_s_settings_count_for_nothing() {
        let preset = AimHelp::Preset {
            mode: 0,
            strength: 50,
        };
        assert!(decided(AimHelp::Off, ALL, false));
        assert!(decided(preset, ALL, false));
        assert!(!decided(AimHelp::Untouched, ALL, false));
        assert!(!decided(AimHelp::Player { strength: 50 }, ALL, false));
        let no_strength = Parts {
            strength: false,
            ..ALL
        };
        assert!(!decided(AimHelp::Off, no_strength, false));
        assert!(!decided(AimHelp::Off, ALL, true), "the mode was refused");
    }

    #[test]
    fn a_change_is_told_once_with_what_is_left_undone() {
        let untouched = AimHelp::Untouched;
        assert_eq!(line(untouched, untouched, ALL), None, "never on a server");
        let told = |help, was, parts| line(help, was, parts).unwrap();
        assert_eq!(
            told(AimHelp::Off, untouched, ALL),
            "aim assist: off on this server"
        );
        assert_eq!(line(AimHelp::Off, AimHelp::Off, ALL), None);
        let preset = AimHelp::Preset {
            mode: 1,
            strength: 50,
        };
        assert_eq!(
            told(preset, AimHelp::Off, ALL),
            "aim assist: assisted_free_aim at 50 %"
        );
        assert_eq!(
            told(untouched, preset, ALL),
            "aim assist: the player's own again"
        );
        let none = Parts {
            strength: false,
            lock_time: false,
            bending: false,
        };
        assert!(told(AimHelp::Off, untouched, none).ends_with("the bending of shots"));
        assert!(!told(preset, untouched, none).contains("bending"));
        let own = AimHelp::Player { strength: 100 };
        assert!(!told(own, untouched, none).contains("NOT"));
    }
}

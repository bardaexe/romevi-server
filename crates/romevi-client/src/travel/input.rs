//! The one button: the game's own interact action, read with `IS_CONTROL_PRESSED`. It follows
//! a controller (Y) and the key the player gave that button in the launcher, with no setting of
//! ours. The control system knows actions by the lower-case joaat of their names.
//!
//! `ROMEVI_TRAVEL_LOG=1` in the game's environment turns on a diagnostic log (read once): the
//! nearest spot once a second, each of [`ACTIONS`] going down while a prompt is up, and each
//! step of a trip.

use std::sync::OnceLock;

use serde_json::json;

use crate::natives::Game;

/// The switch for the diagnostic log.
const LOG: &str = "ROMEVI_TRAVEL_LOG";

/// The interact action the prompt answers to: `INPUT_CONTEXT_Y`.
pub(crate) const INTERACT: u32 = 0xD51B_784F;

/// Actions watched by the diagnostic log, so a wrong [`INTERACT`] is found in one visit.
pub(crate) const ACTIONS: [(&str, u32); 9] = [
    ("INPUT_CONTEXT_Y", INTERACT),
    ("INPUT_CONTEXT", 0xB73B_CA77),
    ("INPUT_CONTEXT_X", 0xE3BF_959B),
    ("INPUT_CONTEXT_A", 0x5181_713D),
    ("INPUT_CONTEXT_B", 0x3B24_C470),
    ("INPUT_ENTER", 0xCEFD_9220),
    ("INPUT_FRONTEND_ACCEPT", 0xC7B5_340A),
    ("INPUT_TALK", 0x7DCA_9C75),
    ("INPUT_PICKUP", 0xE636_0A8E),
];

/// Whether the diagnostic log is on.
pub(crate) fn logging() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var(LOG).as_deref() == Ok("1"))
}

fn pressed(game: &Game, action: u32) -> bool {
    game.bool("IS_CONTROL_PRESSED", &[json!(0), json!(action)])
}

/// Whether the interact button is down.
pub(crate) fn held(game: &Game) -> bool {
    pressed(game, INTERACT)
}

/// The watched actions that were down last frame, for the diagnostic log.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    down: [bool; ACTIONS.len()],
}

impl Watch {
    /// Log each watched action that went down since the last call.
    pub(crate) fn watch(&mut self, game: &Game) {
        for ((name, action), was) in ACTIONS.iter().zip(self.down.iter_mut()) {
            let down = pressed(game, *action);
            if down && !*was {
                tracing::info!("travel: {name} down");
            }
            *was = down;
        }
    }

    /// Nothing is watched now: the next press is new.
    pub(crate) fn reset(&mut self) {
        self.down = [false; ACTIONS.len()];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::natives::{self, Kind};

    #[test]
    fn the_actions_are_the_lower_case_hashes_of_their_names() {
        for (name, hash) in ACTIONS {
            assert_eq!(natives::joaat(&name.to_ascii_lowercase()), hash, "{name}");
        }
        // The control system's own spelling for this build (jump).
        assert_eq!(natives::joaat("input_jump"), 0xD9D0_E1C0);
    }

    #[test]
    fn the_button_is_read_with_an_int_and_a_hash() {
        let native = natives::table().find("IS_CONTROL_PRESSED").unwrap();
        let kinds: Vec<_> = native.parameters.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [Kind::Int32, Kind::Hash]);
        assert_eq!(native.result, Some(Kind::Bool));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A developer's probe of the pause menu: what the first list is made of, what a press on each
//! entry does, and how Settings makes its tabs and rows, all told in the log. Off unless the
//! environment has [`ENV`]; then its hooks go in at attach. Nothing of it runs in a player's
//! game.
//!
//! With `1` it only looks. The words `tab`, `only` and `open` each add one step that changes the
//! menu ([`Setting`]).

mod hooks;
mod notes;
mod setting;
mod steps;

use std::sync::OnceLock;
use std::time::Instant;

pub use setting::{ENV, Setting};

use super::{apps, code, machine};
use crate::image::Image;

static SETTING: OnceLock<Setting> = OnceLock::new();

/// The setting in force, once the hooks are in.
fn setting() -> Option<&'static Setting> {
    SETTING.get()
}

/// Put the probe's hooks in, as `setting` asks. `Err` says why there are none, or which is
/// missing: the probe then does nothing.
///
/// # Safety
/// While the runtime attaches the framework, before any game thread runs.
pub unsafe fn install(image: &Image, setting: Setting) -> Result<(), String> {
    // The list menu checks the text lookup's bytes too: before they are replaced.
    crate::ui::list_menu::supported(image);
    if !code::supported(image) {
        return Err("this game's pause menu is not where it is expected".into());
    }
    if !super::rows::prepare(image) {
        return Err("the button row's class cannot be read".into());
    }
    // SAFETY: the caller's promise; the bytes were checked just now.
    unsafe { hooks::install(image) }?;
    // Last: until it is set the hooks pass everything through.
    SETTING
        .set(setting)
        .map_err(|_| "it was installed before".into())
}

/// What the probe keeps between ticks. The tick's alone.
#[derive(Default)]
pub struct Watch {
    /// The pause menu's and Settings' phases as last told.
    phases: Option<[Option<u8>; 2]>,
    /// The state machine was told.
    machine_told: bool,
    steps: steps::Steps,
}

impl Watch {
    /// Once a frame on the framework's thread: do the steps that are due, and give the lines for
    /// the log. `in_play`: the player stands in the world with no menu up.
    ///
    /// # Safety
    /// On the framework's script thread, inside its scope.
    pub unsafe fn tick(&mut self, image: &Image, in_play: bool, now: Instant) -> Vec<String> {
        let Some(setting) = setting() else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        let phases = [apps::PAUSE_MENU, apps::SETTINGS].map(|app| apps::phase(image, app));
        let shown = phases
            .iter()
            .flatten()
            .any(|&phase| phase != apps::PHASE_IDLE);
        hooks::watch(shown);
        if self.phases != Some(phases) {
            self.phases = Some(phases);
            lines.push(format!(
                "phases: the pause menu {:?}, Settings {:?}",
                phases[0], phases[1]
            ));
        }
        if shown && !self.machine_told {
            self.machine_told = true;
            lines.extend(states(image));
        }
        // SAFETY: the caller's promise.
        unsafe { self.steps.tick(image, setting, in_play, now, &mut lines) };
        lines.extend(hooks::lines(image));
        lines
    }
}

/// The pause menu's state machine, a line a state.
fn states(image: &Image) -> Vec<String> {
    let Some(app) =
        apps::manager(image).and_then(|manager| apps::find(image, manager, apps::PAUSE_MENU))
    else {
        return vec!["state: the pause menu's app was not found".into()];
    };
    let states = machine::read(image, image.at(0), app.at);
    if states.is_empty() {
        return vec!["state: the pause menu's machine was not found".into()];
    }
    states.iter().map(state_line).collect()
}

fn state_line(state: &machine::State) -> String {
    let events: Vec<String> = state
        .events
        .iter()
        .map(|(event, target)| format!("{event:08X}->{target:08X}"))
        .collect();
    let action = match state.action {
        Some((class, [first, second])) => {
            format!("action +{class:#X} ({first:08X}, {second:08X})")
        }
        None => "no action".into(),
    };
    format!(
        "state {}{:08X}: {action}; {} events: {}",
        "  ".repeat(state.depth),
        state.name,
        state.event_count,
        events.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_is_told_with_its_events() {
        let state = machine::State {
            name: 0x0F5C_514C,
            depth: 1,
            events: vec![(0x728E_4B44, 0xB51A_6A1A)],
            event_count: 1,
            action: Some((0x658_E860, [0x7241_7E17, 0xD174_B801])),
        };
        assert_eq!(
            state_line(&state),
            "state   0F5C514C: action +0x658E860 (72417E17, D174B801); 1 events: \
             728E4B44->B51A6A1A"
        );
    }
}

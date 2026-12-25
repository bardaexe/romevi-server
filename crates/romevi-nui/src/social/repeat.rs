// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A key held down in the overlay repeats, as it does everywhere else in Windows: the game says
//! only that a key went down and up. How soon and how often is the player's own keyboard
//! setting.

use std::time::{Duration, Instant};

/// Backspace, the arrows and the keys beside them, by their virtual keys.
const BACKSPACE: u32 = 0x08;
const DELETE: u32 = 0x2e;
/// Page Up, Page Down, End, Home and the four arrows follow each other.
const PAGE_UP: u32 = 0x21;
const DOWN_ARROW: u32 = 0x28;

/// Windows' delays before the first repeat: this much for each step of the setting (0 to 3).
const DELAY_STEP: Duration = Duration::from_millis(250);
const MAX_DELAY_STEP: u32 = 3;
/// Windows' speeds: 2.5 repeats a second at setting 0, 30 at 31.
const SLOWEST: f64 = 2.5;
const FASTEST: f64 = 30.0;
const MAX_SPEED: u32 = 31;
/// A repeat this late starts the count again rather than being caught up: after a pause of the
/// host's a held key does not run on by itself.
const LATE: Duration = Duration::from_millis(200);

/// How a held key repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// How long after it went down.
    pub delay: Duration,
    /// The time between two repeats.
    pub every: Duration,
}

impl Pace {
    /// The pace of Windows' two keyboard settings: the delay (0 to 3) and the speed (0 to 31).
    pub fn of(delay: u32, speed: u32) -> Self {
        let share = f64::from(speed.min(MAX_SPEED)) / f64::from(MAX_SPEED);
        let rate = SLOWEST + (FASTEST - SLOWEST) * share;
        Self {
            delay: DELAY_STEP * (delay.min(MAX_DELAY_STEP) + 1),
            every: Duration::from_secs_f64(1.0 / rate),
        }
    }
}

#[cfg(windows)]
impl Pace {
    /// The player's own settings; Windows' defaults where it does not say.
    pub fn of_player() -> Self {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETKEYBOARDDELAY, SPI_GETKEYBOARDSPEED, SYSTEM_PARAMETERS_INFO_ACTION,
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        let ask = |setting: SYSTEM_PARAMETERS_INFO_ACTION| {
            let mut value = 0u32;
            // SAFETY: both settings are a 32-bit number, written into one of ours.
            let asked = unsafe {
                SystemParametersInfoW(
                    setting,
                    0,
                    Some((&raw mut value).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            };
            asked.ok().map(|()| value)
        };
        match (ask(SPI_GETKEYBOARDDELAY), ask(SPI_GETKEYBOARDSPEED)) {
            (Some(delay), Some(speed)) => Self::of(delay, speed),
            _ => Self::default(),
        }
    }
}

/// Windows' own defaults.
impl Default for Pace {
    fn default() -> Self {
        Self::of(1, MAX_SPEED)
    }
}

/// The key held last, and when it repeats next. Only the last key pressed repeats, as on every
/// keyboard.
#[derive(Debug, Default)]
pub struct Repeat {
    pace: Pace,
    held: Option<(u32, Option<String>, Instant)>,
}

/// Whether a held `key` that types `text` repeats: what types a character, and the keys that
/// move or delete. Enter, Escape, Tab and shortcuts do not: held a little long they would send
/// twice, close twice, paste twice.
fn repeats(key: u32, text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.is_empty())
        || matches!(key, BACKSPACE | DELETE | PAGE_UP..=DOWN_ARROW)
}

impl Repeat {
    pub fn new(pace: Pace) -> Self {
        Self { pace, held: None }
    }

    /// `key` went down (typing `text`) or up at `now`.
    pub fn key(&mut self, key: u32, down: bool, text: Option<&str>, now: Instant) {
        if down {
            // Any key pressed ends the repeat of the one before.
            self.held =
                repeats(key, text).then(|| (key, text.map(str::to_owned), now + self.pace.delay));
        } else if self.held.as_ref().is_some_and(|(held, ..)| *held == key) {
            self.held = None;
        }
    }

    /// Whether a key is held that repeats.
    pub fn holds(&self) -> bool {
        self.held.is_some()
    }

    /// No key is held any more.
    pub fn stop(&mut self) {
        self.held = None;
    }

    /// The key to press again at `now`, and what it types.
    pub fn due(&mut self, now: Instant) -> Option<(u32, Option<String>)> {
        let (key, text, next) = self.held.as_mut()?;
        if now < *next {
            return None;
        }
        *next = if now.saturating_duration_since(*next) > LATE {
            now + self.pace.every
        } else {
            *next + self.pace.every
        };
        Some((*key, text.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letter X, and Enter, Escape and the left arrow.
    const LETTER: u32 = 0x58;
    const ENTER: u32 = 0x0d;
    const ESCAPE: u32 = 0x1b;
    const LEFT_ARROW: u32 = 0x25;

    fn repeat() -> Repeat {
        Repeat::new(Pace {
            delay: Duration::from_millis(500),
            every: Duration::from_millis(50),
        })
    }

    /// The repeats of `held` from `from` to `to` ms, looked at every 2 ms.
    fn count(held: &mut Repeat, start: Instant, from: u64, to: u64) -> usize {
        (from..to)
            .step_by(2)
            .filter(|ms| held.due(start + Duration::from_millis(*ms)).is_some())
            .count()
    }

    #[test]
    fn a_held_key_repeats_after_the_delay_at_the_player_s_speed_until_it_is_let_go() {
        let start = Instant::now();
        let mut held = repeat();
        held.key(BACKSPACE, true, None, start);
        assert_eq!(count(&mut held, start, 0, 500), 0);
        assert_eq!(count(&mut held, start, 500, 1000), 10);
        held.key(BACKSPACE, false, None, start + Duration::from_secs(1));
        assert_eq!(count(&mut held, start, 1000, 3000), 0);
        // A letter says what it types each time.
        held.key(LETTER, true, Some("x"), start);
        assert_eq!(
            held.due(start + Duration::from_millis(500)),
            Some((LETTER, Some("x".to_owned())))
        );
    }

    #[test]
    fn the_last_key_pressed_repeats_alone_and_a_shortcut_or_enter_never() {
        let start = Instant::now();
        let mut held = repeat();
        held.key(LEFT_ARROW, true, None, start);
        held.key(LETTER, true, Some("x"), start);
        // The one let go is not the one repeating: it goes on.
        held.key(LEFT_ARROW, false, None, start);
        assert_eq!(
            held.due(start + Duration::from_secs(1)).map(|(key, _)| key),
            Some(LETTER)
        );
        for key in [ENTER, ESCAPE] {
            held.key(key, true, None, start);
            assert_eq!(count(&mut held, start, 0, 3000), 0);
        }
        // Control with a letter types nothing.
        held.key(LETTER, true, None, start);
        assert_eq!(count(&mut held, start, 0, 3000), 0);
        held.key(LETTER, true, Some("x"), start);
        held.stop();
        assert_eq!(count(&mut held, start, 0, 3000), 0);
    }

    #[test]
    fn a_pause_of_the_host_is_not_caught_up_with_a_run_of_repeats() {
        let start = Instant::now();
        let mut held = repeat();
        held.key(BACKSPACE, true, None, start);
        // Not looked at for three seconds: one repeat, then the pace again.
        let late = start + Duration::from_secs(3);
        assert!(held.due(late).is_some());
        assert!(held.due(late).is_none());
        assert!(held.due(late + Duration::from_millis(50)).is_some());
    }

    #[test]
    fn windows_two_settings_give_the_pace() {
        let fast = Pace::of(0, 31);
        assert_eq!(fast.delay, Duration::from_millis(250));
        assert_eq!(fast.every.as_millis(), 33);
        let slow = Pace::of(3, 0);
        assert_eq!(slow.delay, Duration::from_secs(1));
        assert_eq!(slow.every, Duration::from_millis(400));
        // Nonsense is held to the settings' bounds.
        assert_eq!(Pace::of(900, 900), Pace::of(3, 31));
    }
}

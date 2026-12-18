// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice's lines in the log. Never logged: device names, audio, levels, other players.

use std::time::{Duration, Instant};

use romevi_voice::state::{Counted, Mode};

use super::settings::Settings;

/// How often the counts go to the log while voice runs and anything was counted.
pub(super) const SUMMARY_EVERY: Duration = Duration::from_secs(60);

/// Why voice is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Off {
    /// Turned off in the launcher.
    Player,
    /// The server hands no voice on.
    Server,
    /// The game has no seat on a server yet.
    NotSeated,
}

/// Whether voice should run, and if not, why. The player's choice first, then the seat, then
/// the server.
pub(super) fn should_run(enabled: bool, seated: bool, server_has_voice: bool) -> Result<(), Off> {
    if !enabled {
        Err(Off::Player)
    } else if !seated {
        Err(Off::NotSeated)
    } else if !server_has_voice {
        Err(Off::Server)
    } else {
        Ok(())
    }
}

pub(super) fn off(why: Off) -> &'static str {
    match why {
        Off::Player => "voice: off (turned off in the launcher)",
        Off::Server => "voice: off (this server has no voice)",
        Off::NotSeated => "voice: off (not on a server yet)",
    }
}

pub(super) fn on(settings: &Settings) -> String {
    match settings.engine.mode {
        Mode::PushToTalk => format!("voice: on, hold {} to talk", settings.key_name),
        Mode::OpenMicrophone => "voice: on, open microphone".to_owned(),
    }
}

fn device(chosen: bool) -> &'static str {
    if chosen {
        "the chosen device"
    } else {
        "Windows' default"
    }
}

pub(super) fn settings(settings: &Settings) -> String {
    let engine = &settings.engine;
    let mode = match engine.mode {
        Mode::PushToTalk => format!("hold {} to talk", settings.key_name),
        Mode::OpenMicrophone => "open microphone".to_owned(),
    };
    format!(
        "voice: settings: {mode}, microphone {}%, volume {}%, noise suppression {}, input {}, output {}",
        engine.microphone_percent,
        engine.volume_percent,
        if engine.noise_suppression {
            "on"
        } else {
            "off"
        },
        device(engine.input.is_some()),
        device(engine.output.is_some()),
    )
}

/// The counts since the last summary, every [`SUMMARY_EVERY`].
pub(super) struct Summary {
    last: Counted,
    at: Instant,
}

impl Summary {
    pub(super) fn new(now: Instant, counted: Counted) -> Self {
        Self {
            last: counted,
            at: now,
        }
    }

    /// The line for the counts since the last one, when it is time and anything was counted.
    pub(super) fn line(&mut self, now: Instant, counted: Counted) -> Option<String> {
        if now.saturating_duration_since(self.at) < SUMMARY_EVERY {
            return None;
        }
        let since = counted.since(&self.last);
        (self.last, self.at) = (counted, now);
        (!since.is_empty()).then(|| {
            format!(
                "voice: last minute: captured {}, sent {}, not sent {}, received {}, unreadable {}, late {}, concealed {}, speakers {}",
                since.captured,
                since.sent,
                since.send_failed,
                since.received,
                since.unreadable,
                since.late,
                since.concealed,
                since.speakers_heard
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_runs_only_when_chosen_seated_and_offered() {
        assert_eq!(should_run(true, true, true), Ok(()));
        assert_eq!(should_run(false, true, true), Err(Off::Player));
        assert_eq!(should_run(true, false, true), Err(Off::NotSeated));
        assert_eq!(should_run(true, true, false), Err(Off::Server));
        assert_eq!(should_run(false, false, false), Err(Off::Player));
    }

    #[test]
    fn the_lines_name_no_device() {
        let mut chosen = Settings::defaults(true);
        chosen.engine.input = Some(romevi_voice::state::Choice {
            id: "{x}".into(),
            name: "Ann's headset".into(),
        });
        let line = settings(&chosen);
        assert!(!line.contains("Ann"), "{line}");
        assert!(
            line.contains("input the chosen device, output Windows' default"),
            "{line}"
        );
        assert_eq!(on(&chosen), "voice: on, hold N to talk");
    }

    #[test]
    fn a_summary_comes_once_a_minute_with_what_was_counted() {
        let start = Instant::now();
        let mut summary = Summary::new(start, Counted::default());
        let counted = Counted {
            sent: 25,
            ..Counted::default()
        };
        assert_eq!(summary.line(start, counted), None);
        let line = summary.line(start + SUMMARY_EVERY, counted).unwrap();
        assert!(line.contains("sent 25"), "{line}");
        // Nothing more counted: no line.
        assert_eq!(summary.line(start + SUMMARY_EVERY * 2, counted), None);
    }
}

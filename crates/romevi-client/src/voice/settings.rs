// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's voice settings, as the launcher answers `voice-settings`:
//!
//! ```json
//! {"enabled": true, "mode": "push", "key": 78, "keyName": "N",
//!  "input": null, "output": {"id": "...", "name": "..."},
//!  "microphone": 100, "volume": 100, "noiseSuppression": true}
//! ```
//!
//! `mode` is `"push"` (hold the talk key) or `"open"` (the open microphone); `input` and
//! `output` null are Windows' default devices.

use std::ops::RangeInclusive;

use romevi_voice::state::{self, Choice, Mode};
use serde::Deserialize;

/// The microphone's volume, in percent.
pub(crate) const MICROPHONE_PERCENT: RangeInclusive<u16> = 50..=150;
/// Other players' voices' volume, in percent.
pub(crate) const VOLUME_PERCENT: RangeInclusive<u16> = 0..=150;
/// The talk key: a Windows virtual key (mouse buttons included).
pub(crate) const KEY: RangeInclusive<u32> = 1..=254;
/// The talk key when the launcher says none: N (its virtual key), which the game's own controls
/// and the launcher's default bindings leave free.
pub(crate) const DEFAULT_TALK_KEY: u32 = 0x4E;
/// The talk key's name when the launcher says none.
pub(crate) const DEFAULT_TALK_KEY_NAME: &str = "N";
/// The longest key name, device id and device name taken, in characters.
const MAX_KEY_NAME: usize = 32;
const MAX_DEVICE_ID: usize = 512;
const MAX_DEVICE_NAME: usize = 256;

/// The settings voice runs with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    /// Voice is on.
    pub(crate) enabled: bool,
    /// The talk key's virtual key, and its name for the player.
    pub(crate) key: u32,
    pub(crate) key_name: String,
    /// What the engine is given: mode, volumes, noise suppression, devices.
    pub(crate) engine: state::Settings,
}

impl Settings {
    /// What voice runs with before the launcher answered, or when it cannot: on as the game was
    /// started (`enabled`), push to talk on [`DEFAULT_TALK_KEY`], everything else as it comes.
    pub(crate) fn defaults(enabled: bool) -> Self {
        Self {
            enabled,
            key: DEFAULT_TALK_KEY,
            key_name: DEFAULT_TALK_KEY_NAME.to_owned(),
            engine: state::Settings::default(),
        }
    }
}

/// Why the launcher's answer was not taken.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refused {
    #[error("it is not the voice settings' shape: {0}")]
    Shape(String),
    #[error("the mode is neither 'push' nor 'open'")]
    Mode,
    #[error("the talk key {0} is not a key")]
    Key(u32),
    #[error("the microphone's volume {0}% is out of bounds")]
    Microphone(u16),
    #[error("the voices' volume {0}% is out of bounds")]
    Volume(u16),
    #[error("a device's id or name is too long")]
    Device,
    #[error("the key's name is too long")]
    KeyName,
}

#[derive(Deserialize)]
struct Device {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    enabled: bool,
    mode: String,
    key: u32,
    key_name: String,
    input: Option<Device>,
    output: Option<Device>,
    microphone: u16,
    volume: u16,
    noise_suppression: bool,
}

fn device(device: Option<Device>) -> Result<Option<Choice>, Refused> {
    let Some(Device { id, name }) = device else {
        return Ok(None);
    };
    if id.chars().count() > MAX_DEVICE_ID || name.chars().count() > MAX_DEVICE_NAME {
        return Err(Refused::Device);
    }
    Ok(Some(Choice { id, name }))
}

/// The launcher's answer, checked against the bounds above.
pub(crate) fn parse(value: &serde_json::Value) -> Result<Settings, Refused> {
    let answer = Answer::deserialize(value).map_err(|error| Refused::Shape(error.to_string()))?;
    let mode = match answer.mode.as_str() {
        "push" => Mode::PushToTalk,
        "open" => Mode::OpenMicrophone,
        _ => return Err(Refused::Mode),
    };
    if !KEY.contains(&answer.key) {
        return Err(Refused::Key(answer.key));
    }
    if answer.key_name.chars().count() > MAX_KEY_NAME {
        return Err(Refused::KeyName);
    }
    if !MICROPHONE_PERCENT.contains(&answer.microphone) {
        return Err(Refused::Microphone(answer.microphone));
    }
    if !VOLUME_PERCENT.contains(&answer.volume) {
        return Err(Refused::Volume(answer.volume));
    }
    Ok(Settings {
        enabled: answer.enabled,
        key: answer.key,
        key_name: answer.key_name,
        engine: state::Settings {
            mode,
            microphone_percent: answer.microphone,
            volume_percent: answer.volume,
            noise_suppression: answer.noise_suppression,
            input: device(answer.input)?,
            output: device(answer.output)?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer() -> serde_json::Value {
        json!({"enabled": true, "mode": "open", "key": 2, "keyName": "Right mouse button",
            "input": null, "output": {"id": "{0.0.0}.{abc}", "name": "Speakers (USB)"},
            "microphone": 125, "volume": 0, "noiseSuppression": false})
    }

    #[test]
    fn the_launchers_answer_is_taken_within_bounds() {
        let settings = parse(&answer()).unwrap();
        assert!(settings.enabled);
        assert_eq!(
            (settings.key, settings.key_name.as_str()),
            (2, "Right mouse button")
        );
        assert_eq!(settings.engine.mode, Mode::OpenMicrophone);
        assert_eq!(settings.engine.microphone_percent, 125);
        assert_eq!(settings.engine.volume_percent, 0);
        assert!(!settings.engine.noise_suppression);
        assert_eq!(settings.engine.input, None);
        assert_eq!(settings.engine.output.unwrap().name, "Speakers (USB)");
        let with = |field: &str, value: serde_json::Value| {
            let mut changed = answer();
            changed[field] = value;
            parse(&changed)
        };
        assert_eq!(with("mode", json!("shout")), Err(Refused::Mode));
        assert_eq!(with("key", json!(0)), Err(Refused::Key(0)));
        assert_eq!(with("key", json!(255)), Err(Refused::Key(255)));
        assert_eq!(with("microphone", json!(49)), Err(Refused::Microphone(49)));
        assert_eq!(with("volume", json!(151)), Err(Refused::Volume(151)));
        assert_eq!(
            with("keyName", json!("x".repeat(MAX_KEY_NAME + 1))),
            Err(Refused::KeyName)
        );
        let long = json!({"id": "x".repeat(MAX_DEVICE_ID + 1), "name": "a"});
        assert_eq!(with("input", long), Err(Refused::Device));
        assert!(matches!(
            with("enabled", json!("yes")),
            Err(Refused::Shape(_))
        ));
        assert!(matches!(parse(&json!(null)), Err(Refused::Shape(_))));
    }

    #[test]
    fn the_defaults_hold_the_talk_key() {
        let defaults = Settings::defaults(true);
        assert!(defaults.enabled);
        assert_eq!(defaults.key, DEFAULT_TALK_KEY);
        assert_eq!(defaults.engine.mode, Mode::PushToTalk);
        assert!(!Settings::defaults(false).enabled);
    }
}

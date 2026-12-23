// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The values a `set <name> <value>` line may give, and how each is checked.
//!
//! A few names are the reader's own, kept in [`Settings`] (voice, weather, the license key,
//! development mode, the relays' secret, the log's level); some are old names that are skipped with a note or refused with a pointer to
//! the starter file (`retired`); the settings the registry lists as variables are checked
//! against what they take; every other name is a variable that resources read. Values are never
//! written to the log: one may be a key or a password.
use super::{Registry, Settings, When, retired};
use anyhow::{Context, bail};

/// The most variables (shared-world settings included) server.cfg may set.
pub(crate) const MAX_VARIABLES: usize = 256;
/// The longest variable name, in bytes.
pub(crate) const MAX_VARIABLE_NAME: usize = 64;
/// The longest variable value, in bytes.
pub(crate) const MAX_VARIABLE_VALUE: usize = 1024;
/// The longest license key, in bytes.
const MAX_LICENSE_KEY: usize = 96;
/// What every license key starts with.
pub(crate) const LICENSE_PREFIX: &str = "romevi_sk_";
/// The fewest and most metres voices carry.
pub(crate) const VOICE_RADIUS: std::ops::RangeInclusive<f32> = 1.0..=100.0;
/// The server's name when server.toml gives none.
pub const DEFAULT_HOSTNAME: &str = "ROME VI dedicated server";
/// The longest server name, in characters.
pub(crate) const MAX_HOSTNAME: usize = 64;
/// The fewest player slots a server has: one, a server for a single player.
pub(crate) const MIN_SLOTS: usize = romevi_session::PLAYER_FLOOR;
/// The longest player name, in characters: a blocked word is no longer.
pub(crate) const MAX_PLAYER_NAME: usize = 20;
/// The longest `[category]` folder name, in bytes, its brackets included.
const MAX_CATEGORY: usize = 66;

impl Settings {
    /// One `set` line: `key` is matched exactly.
    pub(super) fn setting(
        &mut self,
        registry: &Registry,
        key: &str,
        value: &str,
    ) -> anyhow::Result<()> {
        if let Some(retired) = retired::setting(key) {
            return retired.apply();
        }
        match key {
            "world_weather" => {
                let hash = value.parse::<u32>().context("invalid weather hash")?;
                self.world_weather = Some(hash);
            }
            "voice_radius" => {
                let metres = value.parse::<f32>().context("invalid voice radius")?;
                if !metres.is_finite() || !VOICE_RADIUS.contains(&metres) {
                    bail!("voice radius must be 1 to 100 metres");
                }
                self.voice_radius = Some(metres);
            }
            "license_key" if value.is_empty() => self.license_key = None,
            "license_key" => {
                if !value.starts_with(LICENSE_PREFIX) || value.len() > MAX_LICENSE_KEY {
                    bail!("license_key must be the key from the portal (romevi_sk_...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "sv_relay_secret" if value.is_empty() => self.relay_secret = None,
            "sv_relay_secret" => {
                let secret = romevi_relay::Secret::parse(value.trim()).map_err(|_| {
                    anyhow::anyhow!(
                        "sv_relay_secret must be the secret `romevi-relay init` printed (romevi_rs_...)"
                    )
                })?;
                self.relay_secret = Some(secret);
            }
            "development_mode" => {
                self.development = switch(value).context("development_mode must be on or off")?;
            }
            "verbosity" => {
                let level = crate::log::Level::parse(value)
                    .context("verbosity is error, warn, info, debug or trace")?;
                crate::log::set_level(level);
            }
            _ => match registry.setting(key) {
                // A variable, or a setting read at start from the variables (`sv_upnp`):
                // checked, then kept with the variables.
                Some(setting) if setting.variable || setting.when == When::Start => {
                    setting.check(value)?;
                    put_variable(&mut self.convars, key, value.trim());
                }
                _ => self.variable(key, value)?,
            },
        }
        Ok(())
    }

    /// A variable for resources (`Server.GetSetting`): a plain name, a one-line value, and a
    /// bounded number of them.
    fn variable(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        if !valid_variable_name(key) {
            bail!("a variable's name is up to 64 letters, digits, _ - . or :");
        }
        if value.len() > MAX_VARIABLE_VALUE || value.chars().any(char::is_control) {
            bail!("a variable's value is up to 1024 characters on one line");
        }
        if !self.convars.iter().any(|(name, _)| name == key) && self.convars.len() >= MAX_VARIABLES
        {
            bail!("at most 256 variables");
        }
        put_variable(&mut self.convars, key, value);
        Ok(())
    }
}

/// Sets `key` to `value`, in the place of an earlier value of that name if there is one.
fn put_variable(convars: &mut Vec<(String, String)>, key: &str, value: &str) {
    match convars.iter_mut().find(|(name, _)| name == key) {
        Some((_, old)) => *old = value.to_owned(),
        None => convars.push((key.to_owned(), value.to_owned())),
    }
}

/// `on`/`off` and their other spellings.
pub(crate) fn switch(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Whether `name` may be a server's name: up to [`MAX_HOSTNAME`] characters on one line.
pub(crate) fn valid_hostname(name: &str) -> bool {
    name.chars().count() <= MAX_HOSTNAME && !name.chars().any(char::is_control)
}

/// Whether `name` is a `[category]`: a folder of resources, written in brackets.
pub(crate) fn is_category(name: &str) -> bool {
    name.len() > 2
        && name.len() <= MAX_CATEGORY
        && name.starts_with('[')
        && name.ends_with(']')
        && !name[1..name.len() - 1].contains(['[', ']', '/', '\\', '"', '\''])
        && !name.chars().any(char::is_control)
}

/// Whether `name` may be a variable's name: up to [`MAX_VARIABLE_NAME`] letters, digits, `_`,
/// `-`, `.` or `:`.
pub(crate) fn valid_variable_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':');
    !name.is_empty() && name.len() <= MAX_VARIABLE_NAME && name.bytes().all(plain)
}

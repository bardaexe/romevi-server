// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The values the server takes at start, and the limits the files and the console share.
//!
//! A few settings the server keeps itself, in fields of [`Settings`] (voice, weather, the
//! license key, development mode, the relays' secret, the RCON password, the log's level); the others are kept
//! with the variables, which resources read. Values are never written to the log or to a
//! message: one may be a key or a password.
use super::{
    MAX_EVENT_ZONES, Password, Setting, Settings,
    keys::MAX_BLOCKED_NAMES,
    statement::{Says, Statement},
};
use anyhow::{Context, bail};

/// The most variables (shared-world settings included) a server may have.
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
    /// Takes one statement of the files. A permission that changes nothing (one given twice) is
    /// a note, not a reason to stop.
    pub(super) fn take(&mut self, statement: Statement) -> anyhow::Result<()> {
        match statement.says {
            Says::Setting(setting, value) => self.setting(setting, &value)?,
            Says::Variable {
                name,
                value,
                secret,
            } => self.variable(name, &value, secret)?,
            Says::Name(name) => self.hostname = Some(name),
            Says::Slots(slots) => self.capacity = Some(slots),
            Says::Listen(address) => self.address = Some(address),
            Says::BlockedName(word) => {
                if self.blocked_names.len() >= MAX_BLOCKED_NAMES {
                    bail!("at most {MAX_BLOCKED_NAMES} blocked names");
                }
                self.blocked_names.push(word);
            }
            // The first mention of a name keeps its place.
            Says::Start(name) if self.starts.contains(&name) => {
                debug!("setting", "{}: {name} is listed already", statement.spot);
            }
            Says::Start(name) => self.starts.push(name),
            Says::Permission(change) => {
                if let Err(why) = self.permissions.apply(&change) {
                    warn!("setting", "{}: {why}", statement.spot);
                }
            }
            Says::Occluder(line) => {
                self.occluders.retain(|known| known.name != line.name);
                self.occluders.push(line);
            }
            Says::EventZone(zone) => {
                self.event_zones.retain(|known| known.name != zone.name);
                if self.event_zones.len() >= MAX_EVENT_ZONES {
                    bail!("at most {MAX_EVENT_ZONES} zones free of street events");
                }
                self.event_zones.push(zone);
            }
        }
        Ok(())
    }

    /// `setting` is `value`, which it takes.
    fn setting(&mut self, setting: &Setting, value: &str) -> anyhow::Result<()> {
        match setting.name {
            "world_weather" => self.world_weather = Some(value.parse()?),
            "voice_radius" => self.voice_radius = Some(value.parse()?),
            "license_key" if value.is_empty() => self.license_key = None,
            "license_key" => {
                if !value.starts_with(LICENSE_PREFIX) || value.len() > MAX_LICENSE_KEY {
                    bail!("license_key must be the key from the portal ({LICENSE_PREFIX}...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "sv_relay_secret" if value.is_empty() => self.relay_secret = None,
            "sv_relay_secret" => {
                let secret = romevi_relay::Secret::parse(value.trim()).map_err(|_| {
                    anyhow::anyhow!(
                        "relay_secret must be the secret `romevi-relay init` printed (romevi_rs_...)"
                    )
                })?;
                self.relay_secret = Some(secret);
            }
            "rcon_password" => {
                let given = !value.is_empty();
                self.rcon_password =
                    given.then(|| romevi_session::console::Typed::new(value.to_owned()));
            }
            "database_password" => {
                self.database_password = Some(value)
                    .filter(|value| !value.is_empty())
                    .map(Password::new);
            }
            "development_mode" => self.development = switch(value).unwrap_or(false),
            "verbosity" => {
                let level = crate::log::Level::parse(value).context("there is no such level")?;
                self.verbosity = Some(level);
            }
            // The others are kept with the variables, also those read at start (`sv_upnp`).
            name => put_variable(&mut self.convars, name, value.trim()),
        }
        Ok(())
    }

    /// A variable for resources (`Server.GetSetting`); there is a bounded number of them.
    fn variable(&mut self, name: String, value: &str, secret: bool) -> anyhow::Result<()> {
        if !self.convars.iter().any(|(known, _)| *known == name)
            && self.convars.len() >= MAX_VARIABLES
        {
            bail!("at most {MAX_VARIABLES} variables");
        }
        put_variable(&mut self.convars, &name, value);
        if secret && !self.secret_variables.contains(&name) {
            self.secret_variables.push(name);
        }
        Ok(())
    }
}

/// Whether `word` may be blocked in players' names: a part of a name, without white space.
pub(super) fn check_blocked_name(word: &str) -> Result<(), String> {
    let plain = |c: char| !c.is_control() && !c.is_whitespace();
    if word.is_empty() || word.chars().count() > MAX_PLAYER_NAME || !word.chars().all(plain) {
        return Err(format!(
            "a blocked name is one word of up to {MAX_PLAYER_NAME} characters"
        ));
    }
    Ok(())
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

/// Whether `value` may be a variable's value: up to [`MAX_VARIABLE_VALUE`] bytes on one line.
pub(crate) fn valid_variable_value(value: &str) -> bool {
    value.len() <= MAX_VARIABLE_VALUE && !value.chars().any(char::is_control)
}

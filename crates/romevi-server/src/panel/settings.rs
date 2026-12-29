// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner allows the portal ([`Control`], `[portal_control]` in server.toml) and the
//! restarts they plan (`[restarts]`).
//!
//! The portal never changes `[portal_control]`: it is read from the files at every request to the
//! portal, no console command sets it, and an order that would change it is refused
//! ([`super::folder`]).
use std::path::Path;

use super::order::Right;
use crate::config::{self, Registry, Setting, Settings, Takes, Value, place};

const ENABLED: &str = "portal_control";
const RIGHTS: &str = "portal_control_rights";
const ACCOUNTS: &str = "portal_control_accounts";
const STATISTICS: &str = "portal_control_statistics";
const RESTART_AT: &str = "restart_at";
const RESTART_WARNING: &str = "restart_warn_minutes";

/// Whether the portal may control a server whose server.toml does not say. The only place that
/// decides it; server.example.toml, the guide's tables and the pins only repeat it.
pub(crate) const CONTROL_UNLESS_SET: bool = true;
/// Whether the hourly figures are sent when server.toml does not say.
const STATISTICS_UNLESS_SET: bool = true;
/// The most accounts `accounts` lists.
const MAX_ACCOUNTS: usize = 64;
/// The most times of day `at` lists: one an hour.
const MAX_TIMES: usize = 24;
/// The longest warning before a planned restart, and the one when none is set, in minutes.
const LONGEST_WARNING: u64 = 60;
const DEFAULT_WARNING: u64 = 15;
const HOURS_PER_DAY: u32 = 24;
const MINUTES_PER_HOUR: u32 = 60;

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::start(
        ENABLED,
        place("portal_control", "enabled"),
        Takes::Switch,
        Value::Switch(CONTROL_UNLESS_SET),
        module_path!(),
    ),
    Setting::start(
        RIGHTS,
        place("portal_control", "rights"),
        Takes::List {
            most: Right::ALL.len(),
        },
        Value::List(&Right::NAMES),
        module_path!(),
    ),
    Setting::start(
        ACCOUNTS,
        place("portal_control", "accounts"),
        Takes::List { most: MAX_ACCOUNTS },
        Value::Unset,
        module_path!(),
    ),
    Setting::start(
        STATISTICS,
        place("portal_control", "statistics"),
        Takes::Switch,
        Value::Switch(STATISTICS_UNLESS_SET),
        module_path!(),
    ),
    Setting::start(
        RESTART_AT,
        place("restarts", "at"),
        Takes::List { most: MAX_TIMES },
        Value::Unset,
        module_path!(),
    ),
    Setting::start(
        RESTART_WARNING,
        place("restarts", "warn_minutes"),
        Takes::Whole(0, LONGEST_WARNING, " minutes"),
        Value::Whole(DEFAULT_WARNING),
        module_path!(),
    ),
];

/// What the owner allows the portal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// The portal may control this server at all.
    pub enabled: bool,
    /// What it may be used for, by whoever.
    pub rights: Vec<Right>,
    /// The only portal accounts besides the owner's; empty: everyone the owner added there.
    pub accounts: Vec<String>,
    /// The portal is sent the hourly figures.
    pub statistics: bool,
}

impl Control {
    /// Nothing at all: what counts while the settings cannot be read.
    pub(crate) const NONE: Self = Self {
        enabled: false,
        rights: Vec::new(),
        accounts: Vec::new(),
        statistics: false,
    };

    /// `[portal_control]` among server.toml's settings, checked.
    pub fn read(settings: &[(String, String)]) -> anyhow::Result<Self> {
        let rights = match value(settings, RIGHTS) {
            None => Right::ALL.to_vec(),
            Some(words) => words
                .split_whitespace()
                .map(|word| {
                    Right::named(word).ok_or_else(|| {
                        anyhow::anyhow!(
                            "portal_control.rights: there is no right {word}; there are {}",
                            Right::NAMES.join(", ")
                        )
                    })
                })
                .collect::<anyhow::Result<_>>()?,
        };
        Ok(Self {
            enabled: switch(settings, ENABLED, CONTROL_UNLESS_SET),
            rights,
            accounts: value(settings, ACCOUNTS)
                .map(|words| words.split_whitespace().map(str::to_owned).collect())
                .unwrap_or_default(),
            statistics: switch(settings, STATISTICS, STATISTICS_UNLESS_SET),
        })
    }

    /// What the files say now, beginning at `config`. A development server has no license and so no
    /// place on the portal.
    pub fn now(config: &Path, registry: &Registry) -> anyhow::Result<Self> {
        let settings = Settings::look(config, registry)?;
        let mut control = Self::read(&settings.convars)?;
        control.enabled &= !settings.development;
        Ok(control)
    }
}

/// The restarts the owner plans.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restarts {
    /// The times of day, in minutes since midnight by this machine's clock, in order.
    pub at: Vec<u32>,
    /// How long before one the players hear of it first.
    pub warn_minutes: u32,
}

impl Restarts {
    /// `[restarts]` among server.toml's settings, checked.
    pub fn read(settings: &[(String, String)]) -> anyhow::Result<Self> {
        let mut at = value(settings, RESTART_AT)
            .unwrap_or_default()
            .split_whitespace()
            .map(|time| {
                time_of_day(time).ok_or_else(|| {
                    anyhow::anyhow!("restarts.at lists times of day such as \"05:00\", not {time}")
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        at.sort_unstable();
        at.dedup();
        let warn_minutes = value(settings, RESTART_WARNING)
            .and_then(|minutes| minutes.trim().parse().ok())
            .unwrap_or(DEFAULT_WARNING as u32);
        Ok(Self { at, warn_minutes })
    }
}

/// `HH:MM` in minutes since midnight.
fn time_of_day(text: &str) -> Option<u32> {
    let (hours, minutes) = text.split_once(':')?;
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(hours) || !digits(minutes) {
        return None;
    }
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < HOURS_PER_DAY && minutes < MINUTES_PER_HOUR)
        .then_some(hours * MINUTES_PER_HOUR + minutes)
}

/// The last value `settings` have for `name`.
fn value<'a>(settings: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = settings.iter().rev().find(|(key, _)| key == name);
    found.map(|(_, value)| value.as_str())
}

/// The switch `name`; `unless_set` when nothing sets it.
fn switch(settings: &[(String, String)], name: &str, unless_set: bool) -> bool {
    value(settings, name).map_or(unless_set, |text| config::switch(text) == Some(true))
}

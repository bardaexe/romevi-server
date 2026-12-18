// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The owner's update settings in server.cfg, and what this program knows of its own build.
use anyhow::bail;

use crate::config::{self, Setting, Takes, Value, When};

/// `set sv_autoupdate on`: download, check and stage newer builds (off: only say so).
const AUTOUPDATE: &str = "sv_autoupdate";
/// `set sv_updatechannel dev`: the channel whose builds count.
const CHANNEL: &str = "sv_updatechannel";
/// `set sv_autoupdate_restart on`: restart into a staged build once no player is on.
const RESTART: &str = "sv_autoupdate_restart";

/// The channel of the builds everyone gets.
pub(crate) const RELEASE_CHANNEL: &str = "release";
/// The channel of the newest builds, for developers: the portal lists them only to a server whose
/// license key's owner has the developer role.
pub(crate) const DEV_CHANNEL: &str = "dev";
/// The channels a server may follow, as the portal names them.
const CHANNELS: [&str; 2] = [RELEASE_CHANNEL, DEV_CHANNEL];
/// The channels ROME VI no longer publishes: a server.cfg that still names one is refused, with
/// the reason.
const RETIRED_CHANNELS: [&str; 2] = ["alpha", "beta"];
/// The channel when server.cfg names none.
const DEFAULT_CHANNEL: &str = RELEASE_CHANNEL;

/// The update settings, read when the server starts. This module checks their values itself
/// ([`Options::from_variables`]).
pub const SETTINGS: &[Setting] = &[
    start_setting(AUTOUPDATE, Takes::Switch, Value::Switch(false)),
    start_setting(CHANNEL, Takes::Text, Value::Unset),
    start_setting(RESTART, Takes::Switch, Value::Switch(false)),
];

/// A setting of this module, read at start.
const fn start_setting(name: &'static str, takes: Takes, default: Value) -> Setting {
    Setting {
        name,
        takes,
        default,
        owner: module_path!(),
        when: When::Start,
        variable: false,
    }
}

/// What server.cfg says about updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// Download, check and stage a newer build; otherwise only say it is out.
    pub install: bool,
    /// The channel whose newest build counts: release, or dev when the license key's owner is a
    /// developer (release otherwise).
    pub channel: &'static str,
    /// Restart into a staged build as soon as no player is on.
    pub restart_when_empty: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            install: false,
            channel: DEFAULT_CHANNEL,
            restart_when_empty: false,
        }
    }
}

impl Options {
    /// Whether the server follows the Dev channel, so the portal is asked with its license key.
    pub fn follows_dev(&self) -> bool {
        self.channel == DEV_CHANNEL
    }

    /// The update settings among server.cfg's variables, checked.
    pub fn from_variables(variables: &[(String, String)]) -> anyhow::Result<Self> {
        let value = |name: &str| {
            variables
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        let switch = |name: &str| match value(name) {
            None => Ok(false),
            Some(text) => match config::switch(text) {
                Some(on) => Ok(on),
                None => bail!("{name} must be on or off"),
            },
        };
        let channel = match value(CHANNEL).filter(|text| !text.is_empty()) {
            None => DEFAULT_CHANNEL,
            Some(text) => match CHANNELS.iter().find(|c| c.eq_ignore_ascii_case(text)) {
                Some(channel) => channel,
                None if RETIRED_CHANNELS
                    .iter()
                    .any(|retired| retired.eq_ignore_ascii_case(text)) =>
                {
                    bail!(
                        "{CHANNEL} {text}: ROME VI no longer publishes that channel; set {CHANNEL} to release or dev"
                    )
                }
                None => bail!("{CHANNEL} must be release or dev"),
            },
        };
        Ok(Self {
            install: switch(AUTOUPDATE)?,
            channel,
            restart_when_empty: switch(RESTART)?,
        })
    }
}

/// What this program knows of itself: its build number, its system's name on the portal, and
/// whether it runs in the container image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThisBuild {
    /// The release workflow's number; none for a build made by hand.
    pub build: Option<u64>,
    /// `windows` or `linux`: the portal's name for this system; none where no build ships.
    pub platform: Option<&'static str>,
    /// Built for the container image, which is updated by pulling a new image.
    pub image: bool,
}

/// The build number the release workflow compiles in.
const BUILD_VARIABLE: Option<&str> = option_env!("ROMEVI_SERVER_BUILD");
/// `image` when the container image's build made this program.
const PACKAGE_VARIABLE: Option<&str> = option_env!("ROMEVI_SERVER_PACKAGE");

impl ThisBuild {
    /// This program's.
    pub fn current() -> Self {
        Self {
            build: build_number(BUILD_VARIABLE),
            platform: if cfg!(windows) {
                Some("windows")
            } else if cfg!(target_os = "linux") {
                Some("linux")
            } else {
                None
            },
            image: PACKAGE_VARIABLE == Some("image"),
        }
    }

    /// How the log names it: `build 12`, or `a build made by hand`.
    pub fn label(&self) -> String {
        match self.build {
            Some(build) => format!("build {build}"),
            None => "a build made by hand".to_owned(),
        }
    }
}

/// A build number as the release workflow writes it: 1, 2, 3, ... (0, a pull request's, is
/// none).
pub(crate) fn build_number(text: Option<&str>) -> Option<u64> {
    let text = text?.trim();
    if text.is_empty() || text.starts_with('0') || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

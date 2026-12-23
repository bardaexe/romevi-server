// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The updater's steps: a check of the newest build when one is due, then what the owner's
//! settings say to do with a newer one. The time and the player count are given, so the steps
//! run the same in the tests as in the server.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use super::options::{Options, RELEASE_CHANNEL, ThisBuild};
use super::release::{Newest, Release, ReleaseSource};
use super::stage::stage;

/// How often the newest build is looked for after the check at start.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// What the server does after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing more: the next step comes later.
    Wait,
    /// Restart into the staged build of this number: no player is on.
    Restart(u64),
}

/// Looks for newer builds and, as the settings say, tells the owner or stages them.
pub struct Updater {
    source: Box<dyn ReleaseSource>,
    options: Options,
    this: ThisBuild,
    /// The updates folder beside the program.
    folder: PathBuf,
    /// When the next check is due; the first step checks.
    next_check: Option<Instant>,
    /// The build staged by this run, which the next start puts in place.
    staged: Option<u64>,
    /// The newest build the log has named, so a build is named once.
    told: Option<u64>,
    /// The portal refused Dev to this server at the last check, which the log said; it follows
    /// release until a check finds the key's owner is a developer.
    dev_refused: bool,
}

impl Updater {
    pub fn new(
        source: Box<dyn ReleaseSource>,
        options: Options,
        this: ThisBuild,
        folder: PathBuf,
    ) -> Self {
        Self {
            source,
            options,
            this,
            folder,
            next_check: None,
            staged: None,
            told: None,
            dev_refused: false,
        }
    }

    /// One step at `now`: a check when one is due, then a restart into a staged build when the
    /// owner allows it and `players` (none when unknown) is zero.
    pub fn tick(&mut self, now: Instant, players: Option<usize>) -> Step {
        if self.next_check.is_none_or(|due| now >= due) {
            self.next_check = Some(now + CHECK_EVERY);
            self.check();
        }
        match self.staged {
            Some(build) if self.options.restart_when_empty && players == Some(0) => {
                Step::Restart(build)
            }
            _ => Step::Wait,
        }
    }

    /// The build staged by this run, if any.
    pub fn staged(&self) -> Option<u64> {
        self.staged
    }

    /// The channel followed: server.toml's, or release while the portal refuses Dev to this
    /// server's license key.
    pub fn following(&self) -> &'static str {
        if self.dev_refused {
            RELEASE_CHANNEL
        } else {
            self.options.channel
        }
    }

    fn check(&mut self) {
        let Some(platform) = self.this.platform else {
            return;
        };
        let wanted = self.options.channel;
        let answer = match self.source.newest(wanted, platform) {
            Ok(Newest::DeveloperOnly) if wanted != RELEASE_CHANNEL => {
                self.refused_dev();
                self.source
                    .newest(RELEASE_CHANNEL, platform)
                    .map(|newest| (RELEASE_CHANNEL, newest))
            }
            answer => {
                if answer.is_ok() {
                    self.allowed(wanted);
                }
                answer.map(|newest| (wanted, newest))
            }
        };
        match answer {
            Err(error) => warn!(
                "update",
                "could not look for a newer server build: {error:#}"
            ),
            Ok((channel, Newest::Build(release))) => self.found(release, channel),
            Ok((channel, Newest::Nothing | Newest::DeveloperOnly)) => {
                debug!("update", "no server build for {platform} on {channel} yet");
            }
        }
    }

    /// The portal refused Dev: said once, and release is followed so fixes still come.
    fn refused_dev(&mut self) {
        if !self.dev_refused {
            self.dev_refused = true;
            warn!(
                "update",
                "sv_updatechannel {}: the owner of this server's license key is not a developer (Dev needs a license key whose owner has the developer role); following {RELEASE_CHANNEL}, so this server still gets fixes",
                self.options.channel
            );
        }
    }

    /// The portal answered for `channel`: after a refusal of Dev, the log says Dev is followed
    /// again.
    fn allowed(&mut self, channel: &str) {
        if self.dev_refused && channel != RELEASE_CHANNEL {
            self.dev_refused = false;
            info!(
                "update",
                "sv_updatechannel {channel}: the license key's owner is a developer now; following {channel}"
            );
        }
    }

    /// What to do with the newest build of `channel`.
    fn found(&mut self, release: Release, channel: &str) {
        let build = release.build;
        let Some(this) = self.this.build else {
            self.tell_once(build, || {
                format!("this is a build made by hand; the newest on {channel} is build {build}")
            });
            return;
        };
        if build <= this || self.staged == Some(build) {
            debug!("update", "build {this} is the newest on {channel}");
            return;
        }
        if self.this.image {
            self.tell_once(build, || {
                format!("build {build} is out on {channel} (this is build {this}): pull the new image to update")
            });
        } else if !self.options.install {
            self.tell_once(build, || {
                format!("build {build} is out on {channel} (this is build {this}): download it from the portal, or write automatic = true under [updates] in server.toml")
            });
        } else {
            self.install(&release, this);
        }
    }

    /// Downloads, checks and stages `release`; a failure is tried again at the next check.
    fn install(&mut self, release: &Release, this: u64) {
        let build = release.build;
        info!(
            "update",
            "build {build} is out (this is build {this}); downloading it"
        );
        let staged = self
            .source
            .download(release)
            .and_then(|zip| stage(&self.folder, release, &zip));
        match staged {
            Ok(()) => {
                self.staged = Some(build);
                let when = if self.options.restart_when_empty {
                    "at the next start, or as soon as no player is on"
                } else {
                    "at the next start"
                };
                info!(
                    "update",
                    "build {build} is checked and ready: it takes over {when}"
                );
            }
            Err(error) => warn!("update", "build {build} could not be staged: {error:#}"),
        }
    }

    fn tell_once(&mut self, build: u64, message: impl FnOnce() -> String) {
        if self.told != Some(build) {
            self.told = Some(build);
            info!("update", "{}", message());
        }
    }
}
